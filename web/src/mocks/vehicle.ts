// MSW mocks for the vehicle profile (dev/demo only; never contacts NHTSA or any external URL).
// The demo car is a FAKE Model 3 Long Range AWD; its VIN is never part of any response.
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type {
  ChargingCurveCheck, NhtsaDecode, Recall, RecallList, SlowSession, VehicleProfile, VehicleReport, VehicleSettings, VehicleSpec,
} from '@/api/types'
import { median } from '@/lib/insights'
import { validDeliveryDate } from '@/lib/vehicle'
import { car, carById, charges, drives, odometerKm } from './data'

// Under the Pages demo the API lives at /aperture/api/v1 (withBase), like every other mock.
const API_PATH = API_BASE
const latency = () => delay(120 + Math.random() * 200)
const r1 = (v: number) => Math.round(v * 10) / 10

export const vehicleSettings: VehicleSettings = { nhtsa_vin_decode: false, nhtsa_recalls: false }
// Demo only: `?mockNhtsa=1` starts with both lookups on (for screenshots). Off by default, like the real app.
try {
  if (typeof window !== 'undefined' && new URL(window.location.href).searchParams.get('mockNhtsa') === '1') {
    Object.assign(vehicleSettings, { nhtsa_vin_decode: true, nhtsa_recalls: true })
  }
} catch {
  /* not in a browser */
}
let deliveryOverride: string | null = null

export const MOCK_SPEC: VehicleSpec = {
  id: 'm3-lr-awd-2021',
  label: 'Model 3 Long Range AWD (2021–2023)',
  usable_kwh: 77,
  chemistry: 'nca',
  epa_range_km: 568,
  rated_wh_km: 135.6,
  peak_dc_kw: 250,
  battery_warranty: { years: 8, km: 193121, min_retention_pct: 70 },
  drive_unit_warranty: { years: 8, km: 193121, min_retention_pct: 70 },
  confidence: 'approx',
  sources: [
    'https://www.fueleconomy.gov/feg/PowerSearch.do?action=noform&path=1&make=Tesla (EPA range per model year)',
    'https://ev-database.org (usable capacity, peak DC power; secondary)',
    'https://www.tesla.com/support/vehicle-warranty (Battery and Drive Unit Limited Warranty)',
  ],
  matched_on: ['model', 'year', 'drive_code'],
}

const code = (c: string, label: string) => ({ code: c, label, known: label !== 'unknown' })

function nhtsaDecode(): NhtsaDecode {
  return {
    fetched_at: new Date(Date.now() - 3 * 86_400_000).toISOString(),
    make: 'TESLA', model: 'Model 3', model_year: 2021, series: null, trim: 'Long Range AWD', body_class: 'Sedan/Saloon',
    drive_type: 'AWD/All-Wheel Drive', plant_city: 'FREMONT', plant_country: 'UNITED STATES (USA)',
    electrification_level: 'BEV (Battery Electric Vehicle)', battery_type: 'Lithium-Ion/Li-Ion', battery_kwh: null, error_code: '0',
    cross_check: [
      { field: 'model', offline: 'Model 3', nhtsa: 'Model 3', agree: true },
      { field: 'model_year', offline: '2021', nhtsa: '2021', agree: true },
      { field: 'plant', offline: 'Fremont, California, USA', nhtsa: 'FREMONT', agree: true },
    ],
    filled: [],
  }
}

export function mockProfile(): VehicleProfile {
  return {
    car_id: car.id,
    name: car.name,
    vin_masked: '***********000000',
    model_name: 'Model 3',
    model_year: 2021,
    factory: 'Fremont, California, USA',
    drive_unit: 'Dual motor – standard',
    battery: 'Electric',
    chemistry: 'nca',
    chemistry_source: 'spec',
    vehicle_class: 'sedan',
    trim_badging: car.trim_badging,
    marketing_name: 'Long Range',
    wheel_type: car.wheel_type,
    decode: {
      valid_format: true,
      check_digit_ok: true,
      manufacturer: code('5YJ', 'Tesla, Inc. (USA)'),
      region: 'North America',
      model: code('3', 'Model 3'),
      body: code('E', '4-door sedan, left-hand drive'),
      restraints: code('1', 'Seat belts (front row + 3 second row); front, side and knee airbags, passenger occupant detection'),
      battery: code('E', 'Electric'),
      chemistry_hint: 'unknown',
      drive_unit: code('B', 'Dual motor – standard'),
      motors: 2,
      model_year: 2021,
      plant: code('F', 'Fremont, California, USA'),
    },
    spec: MOCK_SPEC,
    wheels: { wheel_type: car.wheel_type ?? 'Aero18', diameter_in: 18, tyre_front: '235/45R18', tyre_rear: '235/45R18', confidence: 'approx' },
    nhtsa: vehicleSettings.nhtsa_vin_decode ? nhtsaDecode() : null,
  }
}

function chargingCurve(): ChargingCurveCheck {
  const rated = MOCK_SPEC.peak_dc_kw!
  const dc = charges
    .map((c) => c.summary)
    .filter((s) => s.kind === 'dc' && s.end_date && (s.power_max_kw ?? 0) > 0 && (s.start_battery_level ?? 100) <= 40)
    .sort((a, b) => b.start_date.localeCompare(a.start_date))
  const slow: SlowSession[] = dc
    .filter((s) => (s.power_max_kw! / rated) * 100 < 50)
    .map((s) => ({
      charge_id: s.id,
      start_date: s.start_date,
      place_name: s.place.geofence_name ?? s.place.address,
      geofence_id: s.place.geofence_id,
      fast_charger_brand: s.fast_charger_brand,
      start_battery_level: s.start_battery_level,
      power_max_kw: r1(s.power_max_kw!),
      ratio_pct: r1((s.power_max_kw! / rated) * 100),
    }))
  const med = median(dc.map((s) => s.power_max_kw!))
  return {
    rated_peak_kw: rated,
    threshold_pct: 50,
    min_start_soc: 40,
    sessions: dc.length,
    median_peak_kw: med == null ? null : r1(med),
    median_ratio_pct: med == null ? null : r1((med / rated) * 100),
    slow: slow.slice(0, 20),
    slow_count: slow.length,
  }
}

function addYears(d: string, y: number) {
  return `${Number(d.slice(0, 4)) + y}${d.slice(4)}`
}

export function mockReport(): VehicleReport {
  const p = mockProfile()
  let km = 0
  let kwh = 0
  for (const d of drives) {
    if (d.summary.distance_km && d.summary.energy_kwh != null) {
      km += d.summary.distance_km
      kwh += d.summary.energy_kwh
    }
  }
  const real = km >= 50 ? r1((kwh * 1000) / km) : null
  const first = drives.length ? drives[0].summary.start_date.slice(0, 10) : '2021-04-01'
  // The demo data only spans a few months; pretend TeslaMate has known the car since spring 2021.
  const teslamateStart = first < '2021-04-01' ? first : '2021-04-01'
  const delivery = deliveryOverride ?? teslamateStart
  const odo = odometerKm() + 52_000
  const today = new Date().toISOString().slice(0, 10)
  const item = (w: VehicleSpec['battery_warranty']) => {
    const ends = addYears(delivery, w.years)
    const days = Math.max(0, Math.round((Date.parse(ends) - Date.parse(today)) / 86_400_000))
    const kmLeft = w.km == null ? null : Math.max(0, Math.round(w.km - odo))
    return { years: w.years, km: w.km, ends_on: ends, days_left: days, km_left: kmLeft, active: days > 0 && (kmLeft == null || kmLeft > 0) }
  }
  const current = 72.9
  const health = r1(Math.min(100, (current / MOCK_SPEC.usable_kwh) * 100))
  return {
    profile: p,
    advice: {
      chemistry: 'nca',
      daily_limit_pct: 80,
      weekly_full: false,
      headline: 'Keep the daily limit around 80 %',
      detail:
        'This car has a nickel-based (NCA/NMC) battery. For daily driving a limit of about 80 % is gentlest on the cells; charge to 100 % only shortly before a long trip and avoid leaving it full.',
    },
    charging_curve: chargingCurve(),
    efficiency: {
      rated_wh_km: MOCK_SPEC.rated_wh_km,
      real_wh_km: real,
      ratio_pct: real == null ? null : r1((real / MOCK_SPEC.rated_wh_km!) * 100),
      distance_km: r1(km),
    },
    warranty: {
      delivery_date: delivery,
      delivery_source: deliveryOverride ? 'override' : 'teslamate',
      odometer_km: r1(odo),
      battery: item(MOCK_SPEC.battery_warranty),
      drive_unit: item(MOCK_SPEC.drive_unit_warranty),
    },
    battery: { nominal_capacity_kwh: MOCK_SPEC.usable_kwh, current_capacity_kwh: current, health_pct: health, degradation_pct: r1(100 - health), basis: 'nominal' },
    delivery_override: deliveryOverride,
    settings: { ...vehicleSettings },
    nhtsa_error: null,
  }
}

// Fake recall records (campaign numbers with a 0000xx serial; not real NHTSA campaigns).
const RECALLS: Recall[] = [
  {
    campaign: '24V000012', report_date: '2024-02-01', component: 'ELECTRICAL SYSTEM: INSTRUMENT CLUSTER',
    summary: 'Demo recall: some warning lights may use a font size smaller than the standard requires.',
    consequence: 'Small warning text may be harder to read.', remedy: 'A free over-the-air software update.', park_it: false, park_outside: false, ota: true,
  },
  {
    campaign: '23V000034', report_date: '2023-12-12', component: 'STEERING',
    summary: 'Demo recall: a driver-assistance control may not warn the driver early enough in some conditions.',
    consequence: 'Reduced driver awareness can increase the risk of a crash.', remedy: 'A free over-the-air software update.', park_it: false, park_outside: false, ota: true,
  },
  {
    campaign: '21V000056', report_date: '2021-11-05', component: 'SUSPENSION: FRONT',
    summary: 'Demo recall: a front suspension fastener may not have been tightened to specification.',
    consequence: 'A loose fastener can affect handling.', remedy: 'Service will inspect and tighten the fastener, free of charge.', park_it: false, park_outside: false, ota: false,
  },
]

export function mockRecalls(): RecallList {
  return {
    enabled: vehicleSettings.nhtsa_recalls,
    make: 'TESLA',
    model: 'Model 3',
    model_year: 2021,
    fetched_at: vehicleSettings.nhtsa_recalls ? new Date(Date.now() - 2 * 3_600_000).toISOString() : null,
    items: vehicleSettings.nhtsa_recalls ? RECALLS : [],
    error: null,
  }
}

function err(status: number, code: string, message: string) {
  return HttpResponse.json({ error: { code, message } }, { status })
}

export const makeVehicleHandlers = (API = API_PATH) => [
  http.get(`${API}/cars/:id/vehicle`, async ({ params }) => {
    if (!carById(Number(params.id))) return err(404, 'not_found', 'no such car')
    await latency()
    return HttpResponse.json(mockReport())
  }),
  http.put(`${API}/cars/:id/vehicle`, async ({ params, request }) => {
    if (request.headers.get('X-Aperture') !== '1') return err(403, 'csrf', 'Missing X-Aperture header')
    if (!carById(Number(params.id))) return err(404, 'not_found', 'no such car')
    const b = (await request.json().catch(() => ({}))) as { delivery_date?: string | null }
    const d = b.delivery_date?.trim() || null
    if (d) {
      const e = validDeliveryDate(d)
      if (e) return err(400, 'bad_request', `delivery_date: ${e}`)
    }
    deliveryOverride = d
    await latency()
    return HttpResponse.json(mockReport())
  }),
  http.get(`${API}/cars/:id/vehicle/recalls`, async ({ params }) => {
    if (!carById(Number(params.id))) return err(404, 'not_found', 'no such car')
    await latency()
    return HttpResponse.json(mockRecalls())
  }),
  http.get(`${API}/vehicle/settings`, async () => {
    await latency()
    return HttpResponse.json(vehicleSettings)
  }),
  http.put(`${API}/vehicle/settings`, async ({ request }) => {
    if (request.headers.get('X-Aperture') !== '1') return err(403, 'csrf', 'Missing X-Aperture header')
    const b = (await request.json().catch(() => ({}))) as Partial<VehicleSettings>
    for (const k of Object.keys(b)) {
      if (k !== 'nhtsa_vin_decode' && k !== 'nhtsa_recalls') return err(422, 'bad_request', `unknown field ${k}`)
    }
    Object.assign(vehicleSettings, b)
    await latency()
    return HttpResponse.json(vehicleSettings)
  }),
]

export const vehicleHandlers = makeVehicleHandlers()
