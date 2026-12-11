use ring::aead::{LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use std::fs;
use std::path::PathBuf;

fn main() {
    let key = fs::read("/Users/s0ukx3z/.supergravity/brain/key").unwrap();
    let unbound = UnboundKey::new(&AES_256_GCM, &key).unwrap();
    let k = LessSafeKey::new(unbound);
    let root = PathBuf::from("/Users/s0ukx3z/.supergravity/brain");
    let mut dirs: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("metadata.json").is_file())
        .collect();
    dirs.sort();
    for dir in dirs {
        let id = dir.file_name().unwrap().to_string_lossy().to_string();
        let ct = fs::read(dir.join("metadata.json")).unwrap();
        let (nonce_b, body) = ct.split_at(12);
        let nonce = Nonce::try_assume_unique_for_key(nonce_b).unwrap();
        let mut in_out = body.to_vec();
        match k.open_in_place(nonce, ring::aead::Aad::empty(), &mut in_out) {
            Ok(_) => {}
            Err(e) => {
                println!("== {id}\n  DECRYPT FAIL: {e}");
                continue;
            }
        }
        in_out.truncate(in_out.len().saturating_sub(16));
        match serde_json::from_slice::<serde_json::Value>(&in_out) {
            Ok(v) => {
                let msgs = v["messages"].as_array();
                let arch = v["archived_messages"].as_array();
                println!("== {id}");
                println!("  title: {}", v["title"].as_str().unwrap_or("?"));
                println!("  updated_at: {}", v["updated_at"].as_str().unwrap_or("?"));
                println!(
                    "  messages: {} archived: {}",
                    msgs.map(|m| m.len()).unwrap_or(0),
                    arch.map(|a| a.len()).unwrap_or(0)
                );
                if let Some(m) = msgs.and_then(|m| m.last()) {
                    let content = m["content"].as_str().unwrap_or("").replace('\n', " | ");
                    let content: String = content.chars().take(140).collect();
                    println!(
                        "  last: {} {} :: {}",
                        m["role"].as_str().unwrap_or("?"),
                        m["created_at"].as_str().unwrap_or("?"),
                        content
                    );
                }
            }
            Err(e) => println!("== {id}\n  JSON FAIL: {e}"),
        }
    }
}
