// Prueba de la lógica de estaciones: compila src/season.ts con el tsc
// del frontend a un temporal y aserta los límites de cada estación.
// Uso: node tests/season-check.mjs
import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const out = mkdtempSync(join(tmpdir(), 'midrive-season-'))
const tsc = join(root, 'frontend', 'node_modules', 'typescript', 'bin', 'tsc')
execFileSync(process.execPath, [
  tsc, join(root, 'frontend', 'src', 'season.ts'),
  '--outDir', out, '--module', 'nodenext', '--target', 'es2022', '--skipLibCheck',
], { stdio: 'inherit' })

const { seasonForDate, resolveSeason } = await import(pathToFileURL(join(out, 'season.js')).href)

const cases = [
  ['2026-01-01', 'navidad'], ['2026-01-06', 'navidad'],
  ['2026-01-07', 'invierno'], ['2026-03-19', 'invierno'],
  ['2026-03-20', 'primavera'], ['2026-06-19', 'primavera'],
  ['2026-06-20', 'verano'], ['2026-09-22', 'verano'],
  ['2026-09-23', 'otono'], ['2026-11-30', 'otono'],
  ['2026-12-01', 'navidad'], ['2026-12-31', 'navidad'],
]
let fail = 0
for (const [iso, expected] of cases) {
  const [y, m, d] = iso.split('-').map(Number)
  const got = seasonForDate(new Date(y, m - 1, d))
  const ok = got === expected
  if (!ok) fail++
  console.log(`${ok ? 'PASS' : 'FAIL'}: ${iso} -> ${got} (esperado ${expected})`)
}
const jun = new Date(2026, 5, 21)
const checks = [
  ['auto en junio = verano', resolveSeason('auto', jun) === 'verano'],
  ['off = sin tema', resolveSeason('off', jun) === ''],
  ['fija navidad en junio', resolveSeason('navidad', jun) === 'navidad'],
]
for (const [label, ok] of checks) {
  if (!ok) fail++
  console.log(`${ok ? 'PASS' : 'FAIL'}: ${label}`)
}
console.log(fail === 0 ? 'SEASON CHECK OK' : `SEASON CHECK FAIL (${fail})`)
process.exit(fail === 0 ? 0 : 1)
