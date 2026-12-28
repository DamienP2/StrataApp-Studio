import type { LookDoc, StudioSet } from './plateau/set';

export type Right = `studio.${'power' | 'computer' | 'jingle' | 'screens' | 'guests' | 'lights' | 'jingles' | 'run' | 'redo' | 'hold' | 'cut' | 'pace' | 'listen' | 'people' | 'invite' | 'record' | 'broadcast' | 'dress' | 'shows' | 'shows.remove' | 'files' | 'files.finish' | 'files.download' | 'files.send' | 'files.remove' | 'setup'}`;
export interface Me { user: { id: string; name: string; display: string; admin: boolean }; rights: Right[]; airs: boolean; version: string; cockpit: string | null; studio: string; studios: Studio[]; own: boolean }
/** Un studio réglé dans le Core. */
export interface Studio { id: string; number: number; name: string }
export interface Input { id: string; name: string; video: boolean; audio: boolean; ok: boolean; app: string | null; /** Motorisée, et elle répond. */ moves: boolean; /** L'ordinateur, ou un retour du mélangeur : jamais une caméra. */ extra: boolean }
export type Kind = 'jingle' | 'in' | 'off' | 'back' | 'image';
/** Un média : une vidéo, un son, une image (`still`). */
export interface Jingle { id: string; name: string; ms: number; video: boolean; still: boolean; kind: Kind }
/** Un média qui passe ; `rest` : un écran à son fond. */
export interface Playing { id: string; name: string; at: number; ms: number; mute: boolean; kind: Kind; still: boolean; repeat: boolean; rest?: boolean }
/** Un écran du plateau. */
export interface Wall { id: string; name: string; tall: boolean; on: Playing | null; asked: string | null }
/** Un invité de Call ; `person` : il est dans l'émission. */
export interface Guest { id: string; name: string; show: string; cam: boolean; mic: boolean; snap: boolean; input: string | null; person: string | null }
export interface Row { id: string; name: string; state: 'wait' | 'ok' | 'warn'; text: string }
/** Le studio allumé ou au repos ; `offAt` : il va s'éteindre seul. */
export interface Power { mode: 'off' | 'starting' | 'on' | 'ending'; rows: Row[]; offAt: number | null }
export interface Person { id: string; name: string; role: string; host: boolean; remote: boolean; cam: string; mic: string; channel: number; frame?: string; invite: string }
export interface Place { cam: string; mic: string; channel: number; frame?: string }
export interface Dress { input: string; on: boolean; names: boolean; item: string }
export type Pace = 'calm' | 'normal' | 'fast';
export interface Show { id: string; name: string; last: number; people: Person[]; free: Place[]; quick: boolean; minutes: number; copy: { server: string; dir: string; all: boolean }; off: string[]; rare: string[]; computer: 'full' | 'side' | ''; jingles: Jingle[]; screens: Record<string, string>; lights: string; sound: string; pace: Pace; manual: boolean; record: string[]; send: string[]; dress: Dress }
export interface Output { id: string; name: string; channel: string; kind: string; cast: boolean; enabled: boolean; on: boolean; status: unknown }
export interface Choice { id: string; name: string; summary?: string }
export interface State {
  power: Power;
  mixer: { kind: 'vmix' | 'atem'; name: string; online: boolean; error: string } | null;
  /** La réalisation a la main ; `next` : ce qu'elle prépare. */
  lead: { at: number; on: string; next: string | null } | null;
  insert: { doc: '' | 'full' | 'side'; jingle: Playing | null };
  walls: Wall[];
  /** Son plateau, et ce que donnent les projecteurs dans chaque ambiance. */
  set: StudioSet;
  looks: Record<string, LookDoc[]>;
  computer: { input: string; ok: boolean; linked: boolean } | null;
  lights: { on: string; error: string | null; scenes: Choice[] } | null;
  guests: { linked: number; list: Guest[] };
  decks: { id: string; name: string; online: boolean; recording: boolean | null; error: string }[];
  store: { name: string; dir: string } | null;
  inputs: Input[];
  shows: { id: string; name: string; last: number; minutes: number; quick: boolean; people: string[]; cam: string | null }[];
  show: Show | null;
  cams: string[] | null;
  air: { cam: string; since: number; why: string; voices: string[] | null; next: { cam: string; why: string } | null; speaker: string | null; log: { at: number; cam: string; why: string; hand: boolean }[]; talk: Record<string, [number, number][] | null> | null };
  roll: { id: string; zero: number; live: boolean; guided: boolean; marks: { kind: string; from: number }[]; at: number; show: string; by: string; files: { name: string; kind: string; ok: boolean; error: string; lost: number }[] } | null;
  outputs: Output[];
  programme: { format: string | null; alive: boolean };
  disk: { full: boolean; hours: number | null; busy: boolean };
  setup: { video: string | null; audio: string | null; videos: Choice[]; audios: Choice[]; vertical: boolean };
  servers: Choice[];
  told: [number, string][];
  guide: { who: string; tests: Record<string, { state: Tried; other: string }>; count: { at: number; live: boolean } | null; redo: Redo | null; hold: boolean; ended: number };
  next: string | null;
  day: Record<string, { start: number; end: number; people: { name: string; role: string }[] }>;
  known: { name: string; role: string; at: number }[];
  casts: string[] | null;
  review: { id: string; name: string; show: string; at: number; end: number; ready: boolean; state: '' | 'busy' | 'ok' | 'error'; error: string; progress: number | null }[];
  zone: string | null;
}
export type Tried = 'wait' | 'ok' | 'low' | 'loud' | 'other' | 'mute' | 'dark';
/** La reprise en cours ; `text` : la question (null : pas encore lue, vide : pas comprise). */
export interface Redo { who: string; question: boolean; text: string | null }
export interface Mark { id: string; kind: 'redo' | 'good' | 'hold'; from: number; to: number; on: boolean; who: string; question: boolean; text: string }
export interface File { id: string; name: string; kind: string; file: string; size: number; busy: boolean; error: string; lost: number; sent: { server: string; name: string; state: string; error: string }[] }
export interface Take { id: string; name: string; at: number; end: number; by: string; items: File[]; show: string; marks: Mark[]; guided: boolean; made: { state: string; error: string } }
