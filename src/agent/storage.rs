//! Encrypted conversation persistence, brain-directory layout, and artifact mirroring.

use ring::rand::{SecureRandom, SystemRandom};
use std::path::{Path, PathBuf};

use anyhow::Result;
use ring::aead::{LessSafeKey, Nonce, AES_256_GCM};
use zeroize::Zeroizing;

use super::{is_plan_md_path, AgentEngineInner, Conversation, ConversationMessage};

impl AgentEngineInner {
    pub(super) fn home_dir() -> PathBuf {
        if let Some(override_dir) = std::env::var_os("SUPERGRAVITY_HOME_DIR") {
            if !override_dir.is_empty() {
                return PathBuf::from(override_dir);
            }
        }
        directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
            })
    }

    pub(super) fn brain_root() -> PathBuf {
        if let Some(override_dir) = std::env::var_os("SUPERGRAVITY_BRAIN_DIR") {
            if !override_dir.is_empty() {
                return PathBuf::from(override_dir);
            }
        }
        Self::home_dir().join(".supergravity").join("brain")
    }

    pub(super) fn is_valid_conversation_id(conversation_id: &str) -> bool {
        if conversation_id.is_empty() {
            return false;
        }
        let mut components = std::path::Path::new(conversation_id).components();
        matches!(
            (components.next(), components.next()),
            (Some(std::path::Component::Normal(_)), None)
        )
    }

    pub(super) fn brain_dir(conversation_id: &str) -> PathBuf {
        if !Self::is_valid_conversation_id(conversation_id) {
            return Self::brain_root().join("__invalid__");
        }
        Self::brain_root().join(conversation_id)
    }

    pub(super) fn no_project_scratch_dir(conversation_id: &str) -> PathBuf {
        Self::brain_dir(conversation_id).join("scratch")
    }

    pub(super) fn brain_key_path() -> PathBuf {
        Self::brain_root().join("key")
    }

    pub(super) fn load_brain_key() -> Option<Zeroizing<Vec<u8>>> {
        if let Ok(hex) = std::env::var("SUPERGRAVITY_BRAIN_KEY") {
            if let Ok(bytes) = hex::decode(hex.trim()) {
                if bytes.len() == 32 {
                    return Some(Zeroizing::new(bytes));
                }
            }
        }
        let key_path = Self::brain_key_path();
        if let Ok(bytes) = std::fs::read(&key_path) {
            if bytes.len() == 32 {
                return Some(Zeroizing::new(bytes));
            }
        }
        None
    }

    pub(super) fn ensure_brain_key() -> Option<Zeroizing<Vec<u8>>> {
        if let Some(key) = Self::load_brain_key() {
            return Some(key);
        }
        let mut key = [0u8; 32];
        if SystemRandom::new().fill(&mut key).is_ok() {
            let key_path = Self::brain_key_path();
            let _ = crate::fs::write_atomic_sync(&key_path, &key, true);
            return Some(Zeroizing::new(key.to_vec()));
        }
        None
    }

    pub(super) fn aes_key(key: &[u8]) -> LessSafeKey {
        let unbound = ring::aead::UnboundKey::new(&AES_256_GCM, key).expect("invalid AES key");
        LessSafeKey::new(unbound)
    }

    pub(super) fn encrypt_aead(key: &LessSafeKey, plaintext: &[u8]) -> Option<Vec<u8>> {
        let mut nonce_bytes = [0u8; 12];
        if SystemRandom::new().fill(&mut nonce_bytes).is_err() {
            return None;
        }
        let nonce = Nonce::try_assume_unique_for_key(&nonce_bytes).ok()?;
        let mut in_out = plaintext.to_vec();
        key.seal_in_place_append_tag(nonce, ring::aead::Aad::empty(), &mut in_out)
            .ok()?;
        let mut result = nonce_bytes.to_vec();
        result.extend_from_slice(&in_out);
        Some(result)
    }

    pub(super) fn decrypt_aead(key: &LessSafeKey, ciphertext: &[u8]) -> Option<Vec<u8>> {
        if ciphertext.len() < 12 {
            return None;
        }
        let (nonce_bytes, body) = ciphertext.split_at(12);
        let nonce = Nonce::try_assume_unique_for_key(nonce_bytes).ok()?;
        let mut in_out = body.to_vec();
        key.open_in_place(nonce, ring::aead::Aad::empty(), &mut in_out)
            .ok()?;
        // ring decrypts in place but leaves the 16-byte GCM tag at the end;
        // strip it so the plaintext is clean for deserialization.
        in_out.truncate(in_out.len().saturating_sub(16));
        Some(in_out)
    }

    /// Write `bytes` to a sibling temp file and atomically rename it over `path`
    /// so a crash mid-write never leaves a truncated or corrupt file.
    pub(super) async fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
        crate::fs::write_atomic(path, bytes, true).await
    }

    pub(super) async fn persist_conversation(&self, conv: &Conversation) -> Result<()> {
        let dir = Self::brain_dir(&conv.id);
        tokio::fs::create_dir_all(&dir).await?;

        // new_content is not saved: the file on disk is the source of truth, and
        // the Diffs pane reloads it. original_content stays for Revert.
        let mut meta = serde_json::to_value(conv)?;
        if let Some(files) = meta.get_mut("files_changed").and_then(|f| f.as_array_mut()) {
            for f in files {
                if let Some(o) = f.as_object_mut() {
                    o.remove("new_content");
                }
            }
        }
        let meta_json = serde_json::to_string(&meta)?;
        let meta_path = dir.join("metadata.json");
        let meta_bytes = Self::ensure_brain_key()
            .and_then(|key| Self::encrypt_aead(&Self::aes_key(&key), meta_json.as_bytes()))
            .unwrap_or_else(|| {
                tracing::warn!(conversation = %conv.id, "brain key unavailable; saving metadata unencrypted");
                meta_json.into_bytes()
            });
        Self::atomic_write(&meta_path, &meta_bytes).await?;

        let transcript_path = dir.join("transcript.jsonl");
        let mut lines = String::new();
        let mut written_ids = std::collections::HashSet::new();
        for msg in conv.archived_messages.iter().chain(&conv.messages) {
            if !written_ids.insert(msg.id.as_str()) {
                continue;
            }
            if let Ok(line) = serde_json::to_string(msg) {
                lines.push_str(&line);
                lines.push('\n');
            }
        }
        let transcript_bytes = Self::load_brain_key()
            .and_then(|key| Self::encrypt_aead(&Self::aes_key(&key), lines.as_bytes()))
            .unwrap_or_else(|| {
                tracing::warn!(conversation = %conv.id, "brain key unavailable; saving transcript unencrypted");
                lines.into_bytes()
            });
        Self::atomic_write(&transcript_path, &transcript_bytes).await?;
        Ok(())
    }

    pub(super) async fn load_saved_conversations(&self) {
        let root = Self::brain_root();
        if !root.is_dir() {
            return;
        }
        let key = Self::load_brain_key();
        if let Ok(mut entries) = tokio::fs::read_dir(&root).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let meta_path = entry.path().join("metadata.json");
                if meta_path.is_file() {
                    let content = match tokio::fs::read(&meta_path).await {
                        Ok(c) => c,
                        Err(_) => continue,
                    };
                    let plaintext = match &key {
                        Some(k) => {
                            let k = Self::aes_key(k);
                            match Self::decrypt_aead(&k, &content) {
                                Some(p) => p,
                                None => continue,
                            }
                        }
                        None => content,
                    };
                    if let Ok(mut conv) = serde_json::from_slice::<Conversation>(&plaintext) {
                        let active_ids: std::collections::HashSet<_> = conv
                            .messages
                            .iter()
                            .map(|message| message.id.as_str())
                            .collect();
                        let mut archived_ids: std::collections::HashSet<_> = conv
                            .archived_messages
                            .iter()
                            .map(|message| message.id.clone())
                            .collect();
                        let transcript_path = entry.path().join("transcript.jsonl");
                        if let Ok(contents) = tokio::fs::read(&transcript_path).await {
                            let transcript = if let Some(key_bytes) = &key {
                                let key = Self::aes_key(key_bytes);
                                Self::decrypt_aead(&key, &contents)
                            } else {
                                Some(contents)
                            };
                            if let Some(transcript) =
                                transcript.and_then(|bytes| String::from_utf8(bytes).ok())
                            {
                                for line in transcript.lines() {
                                    let Ok(message) =
                                        serde_json::from_str::<ConversationMessage>(line)
                                    else {
                                        continue;
                                    };
                                    if !active_ids.contains(message.id.as_str())
                                        && archived_ids.insert(message.id.clone())
                                    {
                                        conv.archived_messages.push(message);
                                    }
                                }
                            }
                        }
                        self.conversations
                            .write()
                            .await
                            .insert(conv.id.clone(), conv);
                    }
                }
            }
        }
    }

    pub(super) async fn mirror_artifact_to_brain(
        conversation_id: &str,
        path: &str,
        has_artifact_meta: bool,
        content: &str,
    ) {
        let is_plan_or_artifact = has_artifact_meta
            || is_plan_md_path(path)
            || path.ends_with("/task.md")
            || path.ends_with("/walkthrough.md");
        if is_plan_or_artifact {
            let brain_dir = Self::brain_dir(conversation_id);
            if !path.starts_with(&brain_dir.to_string_lossy().to_string()) {
                // Mirror using a sanitized relative path so same-named files from
                // different directories do not collide.
                let rel = std::path::Path::new(path)
                    .components()
                    .filter(|c| matches!(c, std::path::Component::Normal(_)))
                    .map(|c| c.as_os_str().to_string_lossy().replace('/', "_"))
                    .collect::<Vec<_>>()
                    .join("/");
                if !rel.is_empty() {
                    let dest = brain_dir.join(&rel);
                    if let Some(parent) = dest.parent() {
                        let _ = tokio::fs::create_dir_all(parent).await;
                    }
                    let _ = tokio::fs::write(dest, content).await;
                }
            }
        }
    }
}
