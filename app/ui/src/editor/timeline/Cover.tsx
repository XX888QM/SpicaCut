import { CoverDesigner } from '../cover/Designer';

export function CoverPanel({ onClose }: { at: DOMRect; onClose: () => void }) {
  return <CoverDesigner onClose={onClose} />;
}
