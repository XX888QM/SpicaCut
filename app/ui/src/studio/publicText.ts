import { privateLabel } from '../i18n/zh/brand.ts';

const keyMaterial = /-----BEGIN [\w ]*PRIVATE KEY-----|(?:AKIA|ASIA)[A-Z0-9]{16}|\b(?:sk|ghp|xox[baprs])[-_][\w-]{10,}|\bbearer\s+\S+/i;
const assigned = /(?:^|[^a-z0-9])(?:(?:(?:api|access|refresh|session|auth|id|app|client|service|private|secret)[\s_.-]*)?(?:token|secret)|(?:api|access|app|client|private|secret)[\s_.-]*key|password|passwd|passphrase|pwd)["']?(?:\s*[:=]\s*|\s+)\S/i;

export function hasPrivateValue(text: string): boolean {
  const value = text.normalize('NFKC').replace(/\p{Cf}/gu, '');
  return keyMaterial.test(value) || assigned.test(value) || privateLabel.test(value);
}
