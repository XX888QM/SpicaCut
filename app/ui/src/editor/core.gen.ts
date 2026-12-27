import type { Clip, Crop, Source, Speed, Us, WordTime } from './types';
export type Paint = { solid: string } | { linear: { angle: number; stops: [number, string][] } };
export interface TextStyle { align: 'left' | 'center' | 'right'; background?: { opacity: number; pad_x: number; pad_y: number; paint: Paint; radius: number } | null; fill: Paint; font: string; italic: boolean; letter_spacing: number; line_height: number; shadows?: { blur: number; color: string; x: number; y: number }[]; size: number; strokes?: { color: string; width: number }[]; underline: boolean; vertical: boolean; weight: number }
export interface CaptionStyle { anim: { in?: { duration: number; name: string } | null; loop?: { duration: number; name: string } | null; out?: { duration: number; name: string } | null }; balance: boolean; highlight?: string | null; karaoke: 'sung' | 'word' | 'box' | 'pop' | 'color' | 'reveal' | 'fade' | 'rise' | 'pop_in' | 'blur' | 'grow' | 'bump' | 'mark' | 'underline'; max_width?: number | null; second?: TextStyle | null; text: TextStyle; transform: { flip_h: boolean; flip_v: boolean; rotation: number; scale_x: number; scale_y: number; x: number; y: number } }
export interface CueInput { start: Us; end: Us; text: string; words?: WordTime[]; second?: string }
export type Op =
  | { op: 'add_clip'; clip: Partial<Clip> & Pick<Clip, 'source' | 'src_out' | 'start'>; track: string }
  | { op: 'add_cue'; cue: CueInput; id?: string; track: string }
  | { op: 'add_marker'; at: Us; id?: string; label?: string }
  | { op: 'add_timeline'; id?: string; name?: string }
  | { op: 'add_track'; at?: Us; id?: string; kind: 'video' | 'text' | 'sticker' | 'effect' | 'audio' | 'caption'; name?: string }
  | { op: 'add_transition'; clip: string; duration: Us; kind: string }
  | { op: 'break_compound'; clip: string }
  | { op: 'crop'; clip: string; crop: Crop }
  | { op: 'cut_range'; end: Us; start: Us }
  | { op: 'delete'; clips: string[]; ripple?: boolean }
  | { op: 'detach_audio'; clip: string; id?: string }
  | { op: 'duplicate'; clips: string[] }
  | { op: 'duplicate_timeline'; id?: string; name?: string; timeline?: string }
  | { op: 'edit_cue'; clip: string; second?: string; text?: string; words?: WordTime[] }
  | { op: 'freeze'; at: Us; clip: string; duration?: Us; id?: string }
  | { op: 'insert_clip'; at: Us; clip: Partial<Clip> & Pick<Clip, 'source' | 'src_out' | 'start'>; track: string }
  | { op: 'link'; clips: string[] }
  | { op: 'make_compound'; clips: string[]; id?: string }
  | { op: 'mirror'; clip: string; vertical?: boolean }
  | { op: 'move'; clip: string; start: Us; track?: string }
  | { op: 'move_timeline'; timeline: string; to: Us }
  | { op: 'move_track'; to: Us; track: string }
  | { op: 'nest_timeline'; at: Us; id?: string; timeline: string; track?: string }
  | { op: 'open_compound'; clip: string; id?: string }
  | { op: 'overwrite_clip'; at: Us; clip: Partial<Clip> & Pick<Clip, 'source' | 'src_out' | 'start'>; track: string }
  | { op: 'paste'; at: Us; clips: Clip[]; track: string }
  | { op: 'remove_keyframe'; at: Us; clip: string; prop: string }
  | { op: 'remove_marker'; marker: string }
  | { op: 'remove_timeline'; timeline: string }
  | { op: 'remove_track'; track: string }
  | { op: 'remove_transition'; clip: string }
  | { op: 'rename_marker'; label: string; marker: string }
  | { op: 'rename_timeline'; name: string; timeline?: string }
  | { op: 'replace_source'; clip: string; source: Source }
  | { op: 'reverse'; clip: string }
  | { op: 'rotate'; clip: string; degrees: number }
  | { op: 'set'; clip: string; path: string; value: unknown }
  | { op: 'set_cues'; cues: CueInput[]; track: string }
  | { op: 'set_keyframe'; at: Us; clip: string; ease?: 'linear' | 'ease_in' | 'ease_out' | 'ease_in_out' | 'hold'; prop: string; value: number }
  | { op: 'set_marker'; at?: Us; color?: string; marker: string }
  | { op: 'set_project'; path: string; value: unknown }
  | { op: 'set_speed'; clip: string; ripple?: boolean; speed: Speed }
  | { op: 'set_track'; path: string; track: string; value: unknown }
  | { op: 'slip'; by: number; clip: string }
  | { op: 'split'; at: Us; clip: string }
  | { op: 'switch_timeline'; timeline: string }
  | { op: 'trim'; clip: string; edge: 'start' | 'end'; ripple?: boolean; to: Us }
  | { op: 'unlink'; clips: string[] }
;
