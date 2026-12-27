export const editorTakesDrop = (doc: Pick<Document, 'querySelector'>) => !doc.querySelector('[aria-modal="true"]');
