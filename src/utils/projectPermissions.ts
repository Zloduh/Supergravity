import type { ProjectPermissionPreset } from '../types/config';

export function commandApprovalOverrideForPreset(
  preset: ProjectPermissionPreset
): boolean | null {
  return preset === 'always_ask' ? true : null;
}
