import type { Commands } from '../../api/types';
import type { Settings } from '../../api/types';
import type { AiProvider, ExportOptions as ShellExportOptions, Quality, ShellArgs, VideoCodec } from './shell.gen';

type Arg<K extends keyof Commands> = [Commands[K][0]] extends [void] ? {} : NonNullable<Commands[K][0]>;
type Req<T> = { [P in keyof T]-?: {} extends Pick<T, P> ? never : P }[keyof T];
type Msg<X, Text extends string> = [X] extends [never] ? never : X extends string ? `${Text}${X}` : never;
type ObjOf<T> = unknown extends T ? never : NonNullable<T> extends readonly unknown[] ? never : NonNullable<T> extends object ? NonNullable<T> : never;
type Extra<U, S, Text extends string> = [ObjOf<U>] extends [never] ? never : [ObjOf<S>] extends [never] ? never : Msg<Exclude<keyof ObjOf<U>, keyof ObjOf<S>>, Text>;
type Bad<K extends keyof Commands & string> = K extends keyof ShellArgs
  ?
      | Msg<Exclude<keyof Arg<K>, keyof ShellArgs[K]>, `${K}：外壳没有参数 `>
      | Msg<Exclude<Req<ShellArgs[K]>, Req<Arg<K>>>, `${K}：外壳要的参数界面没写成必填：`>
      | { [P in keyof Arg<K> & keyof ShellArgs[K]]: Arg<K>[P] extends ShellArgs[K][P] | undefined ? never : `${K}.${P & string}：类型跟外壳对不上` }[keyof Arg<K> & keyof ShellArgs[K]]
      | { [P in keyof Arg<K> & keyof ShellArgs[K]]: Extra<Arg<K>[P], ShellArgs[K][P], `${K}.${P & string}：外壳没有字段 `> }[keyof Arg<K> & keyof ShellArgs[K]]
  : `${K}：外壳没有这个命令`;

type Nothing<T extends never> = T;
export type ShellOk = Nothing<Bad<keyof Commands & string> & string>;

type Caught<T> = [T] extends [never] ? false : true;
export const selfCheck: Caught<Extra<{ qualty?: string }, ShellExportOptions, 'x：'>> = true;

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
type Must<T extends true> = T;
export type SettingsEnumsOk = [
  Must<Same<Settings['export']['quality'], Quality>>,
  Must<Same<Settings['export']['codec'], VideoCodec>>,
  Must<Same<Settings['ai']['provider'], AiProvider>>,
  Must<Same<NonNullable<import('../../api/types').ExportOptions['quality']>, Quality>>,
  Must<Same<NonNullable<import('../../api/types').ExportOptions['codec']>, VideoCodec>>,
];
