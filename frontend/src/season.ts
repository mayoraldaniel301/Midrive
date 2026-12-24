// Tema de temporada (Parte 3): lógica pura y testeable sin DOM.
// Hemisphere norte (España). Navidad tiene prioridad del 1 dic al 6 ene.

export type Season = 'navidad' | 'invierno' | 'primavera' | 'verano' | 'otono'
export type SeasonPref = 'auto' | Season | 'off'

export const SEASON_LABELS: Record<Season, string> = {
  navidad: 'Navidad',
  invierno: 'Invierno',
  primavera: 'Primavera',
  verano: 'Verano',
  otono: 'Otoño',
}

export function seasonForDate(d: Date): Season {
  const m = d.getMonth() + 1
  const day = d.getDate()
  if ((m === 12 && day >= 1) || (m === 1 && day <= 6)) return 'navidad'
  if ((m === 3 && day >= 20) || m === 4 || m === 5 || (m === 6 && day <= 19)) return 'primavera'
  if ((m === 6 && day >= 20) || m === 7 || m === 8 || (m === 9 && day <= 22)) return 'verano'
  if ((m === 9 && day >= 23) || m === 10 || m === 11) return 'otono'
  return 'invierno'
}

/** '' = sin tema de temporada (diseño normal). */
export function resolveSeason(pref: SeasonPref, now: Date = new Date()): Season | '' {
  if (pref === 'off') return ''
  if (pref === 'auto') return seasonForDate(now)
  return pref
}

export function loadSeasonPref(): SeasonPref {
  try {
    const v = localStorage.getItem('midrive.seasonPref')
    if (v === 'auto' || v === 'off' || v === 'navidad' || v === 'invierno' || v === 'primavera' || v === 'verano' || v === 'otono') {
      return v
    }
  } catch { /* sin storage */ }
  return 'auto'
}
