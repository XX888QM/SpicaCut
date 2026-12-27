import type { Paint } from '../core.gen';
export type { CaptionStyle as CoreCaptionStyle, Paint, TextStyle as CoreTextStyle } from '../core.gen';

export const paintColor = (p: Paint | undefined, def = '#FFFFFF') => (!p ? def : 'solid' in p ? p.solid : p.linear.stops[0]?.[1] ?? def);
