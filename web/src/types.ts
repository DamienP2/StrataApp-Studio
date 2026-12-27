export type Right = `studio.${'run' | 'cut' | 'pace' | 'listen' | 'people' | 'record' | 'broadcast' | 'dress' | 'shows' | 'shows.remove' | 'files' | 'files.download' | 'files.send' | 'files.remove' | 'setup'}`;
export interface Me { user: { id: string; name: string; display: string; admin: boolean }; rights: Right[]; airs: boolean; version: string; cockpit: string | null }
export interface Input { id: string; name: string; video: boolean; audio: boolean; ok: boolean; app: string | null }
export interface Person { id: string; name: string; role: string; host: boolean; remote: boolean; cam: string; mic: string; channel: number }
export interface Dress { input: string; on: boolean; names: boolean; item: string }
export type Pace = 'calm' | 'normal' | 'fast';
export interface Show { id: string; name: string; last: number; people: Person[]; off: string[]; sound: string; pace: Pace; manual: boolean; record: string[]; send: string[]; dress: Dress }
export interface Output { id: string; name: string; channel: string; kind: string; cast: boolean; enabled: boolean; on: boolean; status: unknown }
export interface Choice { id: string; name: string; summary?: string }
export interface State {
  inputs: Input[];
  shows: { id: string; name: string; last: number }[];
  show: Show | null;
  cams: string[] | null;
  air: { cam: string; since: number; why: string; voices: string[] | null; next: { cam: string; why: string } | null; speaker: string | null; log: { at: number; cam: string; why: string; hand: boolean }[]; talk: Record<string, [number, number][] | null> | null };
  roll: { at: number; show: string; by: string; files: { name: string; kind: string; ok: boolean; error: string; lost: number }[] } | null;
  outputs: Output[];
  programme: { format: string | null; alive: boolean };
  disk: { full: boolean; hours: number | null; busy: boolean };
  setup: { video: string | null; audio: string | null; videos: Choice[]; audios: Choice[]; vertical: boolean };
  servers: Choice[];
  told: [number, string][];
  zone: string | null;
}
export interface File { id: string; name: string; kind: string; file: string; size: number; busy: boolean; error: string; lost: number; sent: { server: string; name: string; state: string; error: string }[] }
export interface Take { id: string; name: string; at: number; end: number; by: string; items: File[] }
