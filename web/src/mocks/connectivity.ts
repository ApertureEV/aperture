// MSW mocks for Settings → Vehicle Connectivity (dev/demo only). Fake data: the demo Model 3
// from TeslaMate and a demo R1S mirrored from RivianMate. No VINs, no real hosts.
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type { Connectivity, ConnectivityProvider, ProviderId } from '@/api/types'
import { car } from './data'

const latency = () => delay(120 + Math.random() * 200)

function planned(id: ProviderId, name: string, make: string): ConnectivityProvider {
  return {
    id, name, make, status: 'planned', host: null, config_source: null, mode: 'mirror', vehicles: [], counts: null,
    last_sync_at: null, last_success_at: null, last_error: null, schema_missing: [], syncing: false, setup_env: null,
  }
}

let syncing = false

export function connectivity(now = Date.now()): Connectivity {
  const ago = (min: number) => new Date(now - min * 60_000).toISOString()
  return {
    providers: [
      {
        ...planned('teslamate', 'TeslaMate', 'Tesla'),
        status: 'connected', mode: 'direct', host: 'database:5432/teslamate', config_source: 'env', setup_env: 'DATABASE_URL',
        vehicles: [{ name: car.name, model: car.model ? `Model ${car.model}` : null, model_year: null }],
      },
      {
        ...planned('rivianmate', 'RivianMate', 'Rivian'),
        status: 'connected', host: 'postgres:5432/rivianmate', config_source: 'file', setup_env: 'APERTURE_RIVIANMATE_DATABASE_URL',
        vehicles: [{ name: 'Demo R1S', model: 'R1S', model_year: 2025 }],
        counts: { vehicles: 1, drives: 412, charges: 168, positions: 238_514 },
        last_sync_at: ago(3), last_success_at: ago(3), syncing,
      },
      planned('lucidmate', 'LucidMate', 'Lucid'),
      planned('bydmate', 'BYDMate', 'BYD'),
      planned('xiaomimate', 'XiaomiMate', 'Xiaomi'),
    ],
  }
}

export const connectivityHandlers = [
  http.get(`${API_BASE}/connectivity`, async () => {
    await latency()
    return HttpResponse.json(connectivity())
  }),
  http.post(`${API_BASE}/connectivity/rivianmate/sync`, async () => {
    await latency()
    syncing = true
    setTimeout(() => (syncing = false), 2_500)
    return HttpResponse.json(connectivity(), { status: 202 })
  }),
]
