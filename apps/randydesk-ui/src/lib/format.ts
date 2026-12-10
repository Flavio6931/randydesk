import type { CodecKind } from '../types/randydesk';

/**
 * Paletas de acento para tarjetas de equipos guardados sin miniatura.
 */
export interface CardPalette {
  name: string;
  swatch: string;
  gradient: string;
  accent: string;
}

export const CARD_PALETTES: CardPalette[] = [
  {
    name: 'Cobalto',
    swatch: '#2F81F7',
    gradient: 'from-[#17284A] via-[#131C30] to-[#0E131D]',
    accent: '#2F81F7',
  },
  {
    name: 'Esmeralda',
    swatch: '#10B981',
    gradient: 'from-[#0E332B] via-[#102022] to-[#0E131D]',
    accent: '#10B981',
  },
  {
    name: 'Índigo',
    swatch: '#6366F1',
    gradient: 'from-[#221F4B] via-[#171832] to-[#0E131D]',
    accent: '#6366F1',
  },
  {
    name: 'Ámbar',
    swatch: '#F59E0B',
    gradient: 'from-[#3A2812] via-[#211B16] to-[#0E131D]',
    accent: '#F59E0B',
  },
  {
    name: 'Cian',
    swatch: '#06B6D4',
    gradient: 'from-[#0F313D] via-[#121F2B] to-[#0E131D]',
    accent: '#06B6D4',
  },
  {
    name: 'Carmesí',
    swatch: '#F43F5E',
    gradient: 'from-[#3D1623] via-[#221520] to-[#0E131D]',
    accent: '#F43F5E',
  },
];

export function getCardPalette(colorIdx: number): CardPalette {
  const safe = Math.abs(Math.floor(colorIdx || 0)) % CARD_PALETTES.length;
  return CARD_PALETTES[safe];
}

/** Formatea un ID de 9 dígitos como `123 456 789`, o devuelve la dirección limpia si es IP/host. */
export function formatAddress(raw: string): string {
  const digits = raw.replace(/\s+/g, '');
  if (/^\d{9}$/.test(digits)) {
    return `${digits.slice(0, 3)} ${digits.slice(3, 6)} ${digits.slice(6, 9)}`;
  }
  return raw.trim();
}

/** Normaliza dirección ingresada por el usuario (quita espacios si es ID numérico). */
export function normalizeAddress(raw: string): string {
  const trimmed = raw.trim();
  const digits = trimmed.replace(/\s+/g, '');
  if (/^\d{9}$/.test(digits)) {
    return digits;
  }
  return trimmed;
}

/** Formatea una marca temporal Unix (segundos o ms) a texto relativo en español. */
export function formatRelativeTime(timestamp: number | null | undefined): string {
  if (!timestamp || timestamp <= 0) return 'Nunca';
  const ms = timestamp > 1e12 ? timestamp : timestamp * 1000;
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diffSec < 45) return 'Hace un momento';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `Hace ${diffMin} min`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `Hace ${diffHr} h`;
  const diffDay = Math.floor(diffHr / 24);
  if (diffDay === 1) return 'Ayer';
  if (diffDay < 30) return `Hace ${diffDay} días`;
  const diffMonth = Math.floor(diffDay / 30);
  if (diffMonth < 12) return `Hace ${diffMonth} mes${diffMonth > 1 ? 'es' : ''}`;
  const diffYear = Math.floor(diffMonth / 12);
  return `Hace ${diffYear} año${diffYear > 1 ? 's' : ''}`;
}

/** Formatea tamaños de archivo en B / KB / MB / GB. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let val = bytes / 1024;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(val >= 100 ? 0 : 1)} ${units[idx]}`;
}

/** Formatea segundos restantes de transferencia en formato compacto (~45 s, ~1m 20s, ~2h 15m). */
export function formatEta(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs <= 0) return '';
  if (secs < 60) return `~${Math.ceil(secs)} s`;
  if (secs < 3600) {
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `~${m}m ${s}s`;
  }
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return `~${h}h ${m}m`;
}

/** Etiqueta corta del códec para insignias y selectores. */
export function codecLabel(codec: CodecKind): string {
  switch (codec) {
    case 'H264':
      return 'H.264';
    case 'Jpeg':
      return 'JPEG';
    case 'Lz4Rgba':
      return 'LZ4';
  }
}

/** Convierte un error desconocido de Tauri o JS a mensaje legible. */
export function extractErrorMessage(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim()) return msg;
  }
  try {
    return JSON.stringify(err);
  } catch {
    return 'Error desconocido';
  }
}
