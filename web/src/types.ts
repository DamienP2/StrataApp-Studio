import type { LookDoc, StudioSet } from './plateau/set';

export type Right = `studio.${'power' | 'computer' | 'jingle' | 'screens' | 'guests' | 'lights' | 'jingles' | 'run' | 'redo' | 'hold' | 'cut' | 'pace' | 'listen' | 'people' | 'invite' | 'record' | 'broadcast' | 'dress' | 'shows' | 'shows.remove' | 'files' | 'files.finish' | 'files.download' | 'files.send' | 'files.remove' | 'setup'}`;
export interface Me { user: { id: string; name: string; display: string; admin: boolean }; rights: Right[]; airs: boolean; version: string; cockpit: string | null; studio: string; studios: Studio[]; own: boolean; /** L'adresse de son écran de retour. */ door: string }
/** Un studio réglé dans le Core. */
export interface Studio { id: string; number: number; name: string }
export interface Input { id: string; name: string; video: boolean; audio: boolean; ok: boolean; app: string | null; /** Motorisée, et elle répond. */ moves: boolean; /** `source` : un ordinateur, un lecteur… ; `return` : un retour du mélangeur. */ kind: 'camera' | 'call' | 'dress' | 'return' | 'source'; /** La caméra sait suivre quelqu'un seule. */ follows: boolean; channels: number; /** Sa réponse ; null : rien de demandé, ou pas encore de réponse. */ follow: boolean | null }
export type Kind = 'jingle' | 'in' | 'off' | 'back' | 'image';
/** Un média : une vidéo, un son, une image (`still`). */
export interface Jingle { id: string; name: string; ms: number; video: boolean; still: boolean; kind: Kind; /** '' : en grand ; `side` ; `wall:<écran>`. */ place: string; repeat: boolean; auto: boolean; /** '' : Studio ; un HyperDeck ; `air:<voie>`. */ player: string; clip: string }
/** Un média qui passe ; `rest` : un écran à son fond. */
export interface Playing { id: string; name: string; at: number; ms: number; mute: boolean; kind: Kind; still: boolean; repeat: boolean; rest?: boolean }
/** Un écran du plateau. */
export interface Wall { id: string; name: string; tall: boolean; on: Playing | null; asked: string | null }
/** Un invité de Call ; `person` : il est dans l'émission. */
export interface Guest { id: string; name: string; show: string; cam: boolean; mic: boolean; snap: boolean; input: string | null; person: string | null }
export interface Row { id: string; name: string; state: 'wait' | 'ok' | 'warn'; text: string }
/** Le studio allumé ou au repos ; `offAt` : il va s'éteindre seul. */
export interface Power { mode: 'off' | 'starting' | 'on' | 'ending'; rows: Row[]; offAt: number | null }
export interface Person { id: string; name: string; role: string; host: boolean; remote: boolean; cam: string; mic: string; channel: number; frame?: string; invite: string; /** La caméra suit la personne seule. */ auto?: boolean; size?: Size | ''; /** Sa place à table, à partir de 1 ; 0 : aucune. */ seat?: number }
/** Serré, poitrine, taille. */
export type Size = 'tight' | 'mid' | 'loose';
export type How = 'full' | 'side';
/** Une émission du jour dans Newsroom ; `show` : la même dans Studio. */
export interface Plan { id: string; name: string; show: string; start: number; end: number; people: { name: string; role: string; host: boolean }[] }
export interface Place { cam: string; mic: string; channel: number; frame?: string; auto?: boolean; size?: Size | ''; seat?: number }
export interface Dress { input: string; on: boolean; names: boolean; item: string; items: string[]; title: string; titles: string[]; hand: boolean }
/** Un élément de Graphics. */
export interface Element1 { id: string; name: string; kind: 'name' | 'title' | 'plain' }
export type Pace = 'calm' | 'normal' | 'fast';
export interface Show { id: string; name: string; last: number; people: Person[]; free: Place[]; quick: boolean; minutes: number; copy: { server: string; dir: string; all: boolean }; off: string[]; rare: string[]; /** Ses autres sources, et comment elles se montrent. */ sources: Record<string, How>; jingles: Jingle[]; screens: Record<string, string>; lights: string; sound: string; pace: Pace; manual: boolean; record: string[]; noiso: string[]; to: Record<string, string[]>; tall: boolean; script: string; levels: Record<string, number>; send: string[]; dress: Dress }
export interface Output { id: string; name: string; channel: string; kind: string; cast: boolean; enabled: boolean; on: boolean; status: unknown }
export interface Choice { id: string; name: string; summary?: string }
export interface State {
  power: Power;
  mixer: { kind: 'vmix' | 'atem'; name: string; online: boolean; error: string } | null;
  /** La réalisation a la main ; `next` : ce qu'elle prépare. */
  lead: { at: number; on: string; next: string | null } | null;
  insert: { doc: '' | How; source: string; jingle: Playing | null };
  walls: Wall[];
  /** Son plateau, et ce que donnent les projecteurs dans chaque ambiance. */
  set: StudioSet;
  looks: Record<string, LookDoc[]>;
  lights: { on: string; error: string | null; scenes: Choice[]; /** Chaque projecteur se règle. */ each: boolean } | null;
  guests: { linked: number; list: Guest[] };
  decks: { id: string; name: string; online: boolean; recording: boolean | null; error: string; kind: string; records: string; aux: number; /** Ce qui reste (secondes). */ left: number | null }[];
  players: Choice[];
  loads: Record<string, string> | null;
  ears: boolean;
  elements: Record<string, string>;
  prompt: { show: boolean; on: boolean; wpm: number; pos: number; at: number };
  store: { name: string; dir: string } | null;
  inputs: Input[];
  /** Les places à table. */
  seats: number;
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
  guide: { who: string; page: string; tests: Record<string, { state: Tried; other: string }>; count: { at: number; live: boolean } | null; redo: Redo | null; hold: boolean; ended: number };
  next: string | null;
  day: Plan[];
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
