import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { commandApprovalOverrideForPreset } from '../../src/utils/projectPermissions.ts';

describe('project permission presets', () => {
  it('clears stale command approval overrides unless Always Ask is selected', () => {
    assert.equal(commandApprovalOverrideForPreset('inherit_global'), null);
    assert.equal(commandApprovalOverrideForPreset('default'), null);
    assert.equal(commandApprovalOverrideForPreset('auto'), null);
    assert.equal(commandApprovalOverrideForPreset('always_ask'), true);
  });
});
