export const useApp = () => ({
  go: () => {},
  openSettings: (section = 'general') => { ((window as unknown as { __yxSettings?: string[] }).__yxSettings ??= []).push(section); },
  toast: (text: string) => (window as unknown as { __yxToast?: (t: string) => void }).__yxToast?.(text),
});
export const newDraft = async () => '#/home';
