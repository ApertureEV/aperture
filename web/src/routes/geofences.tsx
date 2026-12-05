import { createFileRoute } from '@tanstack/react-router'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import * as maplibregl from 'maplibre-gl'
import { PolygonLayer, ScatterplotLayer } from '@deck.gl/layers'
import type { PickingInfo } from '@deck.gl/core'
import { Calculator, CloudSync, CloudUpload, CursorPointer, FloppyDisk, MapPin, Plus, SystemRestart, Trash, WarningTriangle, Xmark } from 'iconoir-react'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { useCopyGeofenceToTeslaMate, useDeleteGeofence, useGeofenceSync, useGeofences, useSaveGeofence } from '@/api/queries'
import type { CostSegment, Geofence, GeofenceInput, GeofenceOrigin, GeofenceTariff, RateSchedule, RecalcResult } from '@/api/types'
import { READ_ONLY_HINT, isLocked, showApertureOnlyBadge } from '@/lib/geofenceSync'
import { useApp } from '@/hooks/app'
import { MapView, boundsOf, circlePolygon, haversineM, type MapHandle } from '@/components/map/MapView'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { Card } from '@/components/ui/card'
import { PageHeader } from '@/components/common/PageHeader'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { ConfirmDialog, Dialog } from '@/components/ui/dialog'
import { Input, Label } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { PricingSection } from '@/components/geofences/PricingSection'
import { SegmentBar } from '@/components/charging/CostBreakdown'
import { type PricingMode, browserTimeZone, buildPreset, isAlwaysFree, pricingMode, validateSchedule } from '@/lib/tariff'
import { Slider } from '@/components/ui/slider'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { money, num, shortDate } from '@/lib/format'
import { cn } from '@/lib/utils'
import { ViewOnlyNote, useViewOnly } from '@/components/common/ViewOnly'

export const Route = createFileRoute('/geofences')({ component: GeofencesPage })

interface Draft extends Omit<GeofenceInput, 'id' | 'cost_per_unit' | 'session_fee'> {
  id?: number
  cost_per_unit: number | null
  session_fee: number | null
  pricing: PricingMode
  schedule: RateSchedule
  /** the tariff as loaded (to know what saving changes) */
  tariff: GeofenceTariff | null
  /** where the saved geofence lives (undefined for a new one) */
  origin?: GeofenceOrigin
}

const defaultSchedule = (price: number | null) => buildPreset('free_weekends', { timezone: browserTimeZone(), price: price ?? 0.31 })

const toDraft = (g: Geofence): Draft => {
  // While a schedule is enabled, TeslaMate's flat price lives in `saved_flat`.
  const flat = g.tariff?.enabled && g.tariff.saved_flat ? g.tariff.saved_flat : g
  return {
    id: g.id,
    name: g.name,
    latitude: g.latitude,
    longitude: g.longitude,
    radius: g.radius,
    billing_type: flat.billing_type,
    cost_per_unit: flat.cost_per_unit,
    session_fee: flat.session_fee,
    pricing: pricingMode(g.tariff),
    schedule: g.tariff && !isAlwaysFree(g.tariff.schedule) ? g.tariff.schedule : defaultSchedule(flat.cost_per_unit),
    tariff: g.tariff,
    origin: g.origin,
  }
}
const toInput = (d: Draft): GeofenceInput => ({
  name: d.name,
  latitude: d.latitude,
  longitude: d.longitude,
  radius: d.radius,
  billing_type: d.billing_type,
  cost_per_unit: d.cost_per_unit,
  session_fee: d.session_fee,
})

/** Whether saving changes the time-of-use side. */
function pricingChanged(d: Draft): boolean {
  const was = pricingMode(d.tariff)
  if (d.pricing !== was) return true
  return d.pricing === 'schedule' && JSON.stringify(d.schedule) !== JSON.stringify(d.tariff?.schedule)
}

function priceLabel(g: Geofence, currency: string): string {
  const mode = pricingMode(g.tariff)
  if (mode === 'free') return 'Always free'
  if (mode === 'schedule') return 'Schedule'
  return g.cost_per_unit != null ? `${money(g.cost_per_unit, currency, { digits: 2 })}/${g.billing_type === 'per_kwh' ? 'kWh' : 'min'}` : 'No tariff'
}

function GeofencesPage() {
  const q = useGeofences()
  const { units } = useApp()
  const mapRef = useRef<MapHandle>(null)
  const [draftState, setDraft] = useState<Draft | null>(null)
  // View-only mode: places can be looked at, never edited (no editor, no impact preview, no saves).
  const viewOnly = useViewOnly()
  const sync = useGeofenceSync()
  const draft = viewOnly ? null : draftState
  // Synced but writes are off upstream: TeslaMate geofences open view-only (no markers, no save/delete).
  const locked = isLocked(sync, draft)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const [recalcFor, setRecalcFor] = useState<RecalcTarget | null>(null)
  const save = useSaveGeofence()
  const del = useDeleteGeofence()
  const copy = useCopyGeofenceToTeslaMate()
  const fences = useMemo(() => q.data ?? [], [q.data])
  const impact = useImpact(draft)

  const select = (g: Geofence) => {
    setDraft(toDraft(g))
    mapRef.current?.flyTo(g.longitude, g.latitude, 15)
  }
  const [picked, setPicked] = useState<Geofence | null>(null)
  useEffect(() => {
    if (!picked) return
    mapRef.current?.flyTo(picked.longitude, picked.latitude, 15)
  }, [picked])
  const startNew = (lng: number, lat: number) =>
    setDraft({ name: '', latitude: lat, longitude: lng, radius: 100, billing_type: 'per_kwh', cost_per_unit: null, session_fee: null, pricing: 'flat', schedule: defaultSchedule(null), tariff: null })

  const holder = useRef<HTMLDivElement>(null)

  const layers = useMemo(() => {
    const others = fences.filter((f) => f.id !== draft?.id)
    const overlapIds = new Set(impact.data?.overlaps.map((o) => o.id) ?? [])
    return [
      new PolygonLayer<Geofence>({
        id: 'fences',
        data: others,
        getPolygon: (g) => circlePolygon(g.longitude, g.latitude, g.radius),
        getFillColor: (g) => (overlapIds.has(g.id) ? [217, 119, 6, 40] : [107, 114, 128, 28]),
        getLineColor: (g) => (overlapIds.has(g.id) ? [217, 119, 6, 220] : [107, 114, 128, 200]),
        lineWidthMinPixels: 1.5,
        pickable: true,
        onClick: (info) => {
          if (info.object) {
            setDraft(toDraft(info.object))
            setPicked(info.object)
          }
          return true
        },
        updateTriggers: { getFillColor: [...overlapIds], getLineColor: [...overlapIds] },
      }),
      new ScatterplotLayer<Geofence>({
        id: 'fence-dots',
        data: others,
        getPosition: (g) => [g.longitude, g.latitude],
        getRadius: (g) => g.radius,
        radiusMinPixels: 5,
        radiusMaxPixels: 7,
        getFillColor: (g) => (overlapIds.has(g.id) ? [217, 119, 6, 255] : [107, 114, 128, 255]),
        getLineColor: [255, 255, 255, 230],
        stroked: true,
        lineWidthMinPixels: 1.5,
        pickable: true,
        onClick: (info) => {
          if (info.object) {
            setDraft(toDraft(info.object))
            setPicked(info.object)
          }
          return true
        },
        updateTriggers: { getFillColor: [...overlapIds] },
      }),
      draft
        ? new PolygonLayer<number>({
            id: 'draft',
            data: [0],
            getPolygon: () => circlePolygon(draft.longitude, draft.latitude, draft.radius),
            getFillColor: [0, 111, 255, 30],
            getLineColor: [0, 111, 255, 255],
            lineWidthMinPixels: 2,
            updateTriggers: { getPolygon: [draft.latitude, draft.longitude, draft.radius] },
          })
        : null,
    ]
  }, [fences, draft, impact.data, setDraft])

  // Draggable centre + radius handle markers.
  const centre = useRef<maplibregl.Marker | null>(null)
  const handle = useRef<maplibregl.Marker | null>(null)
  const draftRef = useRef(draft)
  const lockedRef = useRef(locked)
  useEffect(() => {
    draftRef.current = draft
    lockedRef.current = locked
  })
  const syncMarkers = useCallback(() => {
    const map = mapRef.current?.map
    const d = lockedRef.current ? null : draftRef.current
    if (!map) return
    if (!d) {
      centre.current?.remove()
      handle.current?.remove()
      centre.current = handle.current = null
      return
    }
    const hp = handlePos(d)
    if (!centre.current) {
      const el = document.createElement('div')
      el.className = 'size-4 rounded-full border-[3px] border-white bg-[var(--accent)] shadow-[0_1px_3px_rgba(0,0,0,0.3)] cursor-grab'
      el.setAttribute('aria-label', 'Drag to move geofence')
      centre.current = new maplibregl.Marker({ element: el, draggable: true }).setLngLat([d.longitude, d.latitude]).addTo(map)
      centre.current.on('drag', () => {
        const p = centre.current!.getLngLat()
        setDraft((x) => (x ? { ...x, latitude: p.lat, longitude: p.lng } : x))
      })
    } else centre.current.setLngLat([d.longitude, d.latitude])
    if (!handle.current) {
      const el = document.createElement('div')
      el.className = 'size-3.5 rounded-full border-2 border-[var(--accent)] bg-white shadow-[0_1px_3px_rgba(0,0,0,0.3)] cursor-ew-resize'
      el.setAttribute('aria-label', 'Drag to resize geofence')
      handle.current = new maplibregl.Marker({ element: el, draggable: true }).setLngLat(hp).addTo(map)
      handle.current.on('drag', () => {
        const p = handle.current!.getLngLat()
        const cur = draftRef.current
        if (!cur) return
        const r = Math.max(10, Math.min(5000, Math.round(haversineM(cur.latitude, cur.longitude, p.lat, p.lng))))
        setDraft((x) => (x ? { ...x, radius: r } : x))
      })
      handle.current.on('dragend', () => {
        const cur = draftRef.current
        if (cur) handle.current?.setLngLat(handlePos(cur))
      })
    } else if (!(handle.current as unknown as { _isDragging?: boolean })._isDragging) handle.current.setLngLat(hp)
  }, [])
  useEffect(() => {
    syncMarkers()
  }, [draft, locked, syncMarkers])
  useEffect(
    () => () => {
      centre.current?.remove()
      handle.current?.remove()
    },
    [],
  )

  const bounds = useMemo(() => boundsOf(fences.map((f) => [f.longitude, f.latitude])), [fences])
  const valid = draft != null && draft.name.trim().length > 0 && draft.radius > 0 && (draft.pricing !== 'schedule' || validateSchedule(draft.schedule) == null)

  const doSave = () => {
    if (!draft || !valid) return
    const recalculable = impact.data?.charges_cost_recalculable ?? 0
    const changed = pricingChanged(draft)
    save.mutate(
      { id: draft.id, input: toInput(draft), pricing: changed ? { mode: draft.pricing, schedule: draft.schedule, current: draft.tariff } : undefined },
      {
        onSuccess: (g) => {
          setDraft(toDraft(g))
          const count = changed ? Math.max(recalculable, g.stats.charges) : recalculable
          if (count > 0) setRecalcFor({ id: g.id, name: g.name, count, schedule: g.tariff?.enabled ?? false })
        },
      },
    )
  }

  return (
    <div ref={holder} className="space-y-10">
      <PageHeader
        title="Geofences"
        eyebrow={sync === 'aperture_only' ? 'Aperture only' : undefined}
        subtitle={
          sync === 'aperture_only' ? (
            'Name places and set what charging there costs. These stay in Aperture: TeslaMateApi can’t share geofences with your TeslaMate yet.'
          ) : (
            <>
              Name places and set what charging there costs.
              {sync === 'synced' || sync === 'synced_read_only' ? (
                <span data-geofence-sync={sync} className="mt-1.5 flex items-center gap-1.5 text-xs text-subtle">
                  <CloudSync className="size-3.5 shrink-0" aria-hidden />
                  {sync === 'synced' ? 'Synced with TeslaMate' : 'Synced with TeslaMate · TeslaMate geofences are view-only'}
                </span>
              ) : null}
            </>
          )
        }
        actions={
          viewOnly ? (
            <ViewOnlyNote>View-only: places can't be edited</ViewOnlyNote>
          ) : (
          <Button
            onClick={() => {
              const c = mapRef.current?.map?.getCenter()
              if (c) startNew(c.lng, c.lat)
            }}
          >
            <Plus /> New geofence
          </Button>
          )
        }
      />
      <div className="grid gap-5 lg:grid-cols-[420px_1fr]">
        <div className="order-2 min-w-0 space-y-5 lg:order-1">
          {draft ? (
            <Editor
              draft={draft}
              setDraft={setDraft}
              impact={impact}
              currency={units.currency}
              saving={save.isPending}
              saveError={save.error}
              valid={valid}
              onSave={doSave}
              onCancel={() => setDraft(null)}
              onDelete={() => setConfirmDelete(true)}
              locked={locked}
              apertureOnly={draft.id != null && draft.origin != null && showApertureOnlyBadge(sync, { origin: draft.origin })}
              copy={
                sync === 'synced' && draft.id != null && draft.origin === 'aperture'
                  ? {
                      pending: copy.isPending,
                      error: copy.error,
                      run: () => {
                        if (draft.id != null) copy.mutate(draft.id, { onSuccess: (g) => setDraft(toDraft(g)) })
                      },
                    }
                  : null
              }
            />
          ) : null}
          <Card className="overflow-hidden">
            {q.isLoading ? (
              <div className="space-y-2 p-3">
                {[0, 1, 2].map((i) => (
                  <Skeleton key={i} className="h-14" />
                ))}
              </div>
            ) : q.isError ? (
              <ErrorState error={q.error} onRetry={() => q.refetch()} />
            ) : !fences.length ? (
              <EmptyState icon={<MapPin />} title="No geofences yet" hint={viewOnly ? undefined : 'Click anywhere on the map to add one.'} />
            ) : (
              <ul className="space-y-0.5 p-2">
                {fences.map((g) => (
                  <li key={g.id}>
                    <button type="button" onClick={() => select(g)} className={cn('flex w-full items-center gap-3 rounded-lg px-3 py-3 text-left transition-colors duration-[250ms] hover:bg-inset', draft?.id === g.id && 'bg-inset')}>
                      <div className="grid size-9 shrink-0 place-items-center rounded-full bg-inset text-muted">
                        <MapPin className="size-4" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="truncate text-sm font-medium">{g.name}</span>
                          {showApertureOnlyBadge(sync, g) ? (
                            <Badge tone="neutral" className="shrink-0 px-2 text-[11px]">
                              Aperture only
                            </Badge>
                          ) : null}
                        </div>
                        <div className="text-xs text-subtle">
                          {num(g.radius)} m · {g.stats.charges} charges · {g.stats.drives_start + g.stats.drives_end} drives
                        </div>
                      </div>
                      <div className={cn('shrink-0 text-right text-xs tabular', pricingMode(g.tariff) === 'flat' ? 'text-muted' : 'text-accent')}>{priceLabel(g, units.currency)}</div>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Card>
        </div>
        <Card className="relative order-1 h-[52vh] min-h-80 overflow-hidden lg:order-2 lg:h-[640px]">
          <MapView
            ref={mapRef}
            className="absolute inset-0"
            layers={layers}
            getTooltip={fenceTooltip}
            fitTo={draft ? null : bounds}
            fitPadding={80}
            onLoad={() => syncMarkers()}
            onClick={(e) => {
              if (!draftRef.current) startNew(e.lngLat.lng, e.lngLat.lat)
            }}
          >
            {viewOnly ? null : !draft ? (
              <div className="pointer-events-none absolute left-4 top-4 z-10 flex items-center gap-2 whitespace-nowrap rounded-full bg-popover px-3 py-1.5 text-[13px] text-muted shadow-pop">
                <CursorPointer className="size-3.5" /> Click the map to add a geofence
              </div>
            ) : locked ? null : (
              <div className="pointer-events-none absolute left-4 right-16 top-4 z-10 w-fit rounded-full bg-popover px-3 py-1.5 text-[13px] text-muted shadow-pop">
                Drag the center to move · drag the white handle to resize
              </div>
            )}
          </MapView>
        </Card>
      </div>
      <ConfirmDialog
        open={confirmDelete}
        onOpenChange={setConfirmDelete}
        destructive
        title={`Delete “${draft?.name}”?`}
        description="Drives and charges linked to this geofence will be unlinked. Their recorded costs stay as they are."
        confirmLabel="Delete"
        onConfirm={() => {
          if (draft?.id != null) del.mutate(draft.id, { onSuccess: () => setDraft(null) })
        }}
      />
      <RecalcDialog key={recalcFor?.id ?? 'none'} target={recalcFor} onClose={() => setRecalcFor(null)} currency={units.currency} />
    </div>
  )
}

function fenceTooltip(info: PickingInfo) {
  const g = info.object as Geofence | undefined
  if (!g || info.layer?.id !== 'fence-dots' && info.layer?.id !== 'fences') return null
  return {
    text: `${g.name} · ${Math.round(g.radius)} m`,
    style: { background: 'var(--bg-elev)', color: 'var(--fg)', border: '1px solid var(--border)', borderRadius: '6px', padding: '4px 8px', fontSize: '12px', boxShadow: '0 4px 12px rgba(0,0,0,.08)' },
  }
}

function handlePos(d: Draft): [number, number] {
  const dLng = d.radius / (111_320 * Math.cos((d.latitude * Math.PI) / 180))
  return [d.longitude + dLng, d.latitude]
}

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value)
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms)
    return () => clearTimeout(t)
  }, [value, ms])
  return v
}

function useImpact(draft: Draft | null) {
  // Only the fields the impact depends on (not the schedule).
  const key = useDebounced(draft ? JSON.stringify({ ...toInput(draft), id: draft.id }) : '', 400)
  const q = useQuery({
    queryKey: ['geofence-impact', key],
    enabled: key !== '',
    placeholderData: keepPreviousData,
    queryFn: ({ signal }) => {
      const d = JSON.parse(key) as GeofenceInput & { id?: number }
      return api.geofenceImpact({ ...d, name: d.name || 'Untitled', ...(d.id != null ? { id: d.id } : {}) }, signal)
    },
  })
  return { data: draft ? (q.data ?? null) : null, loading: q.isFetching, error: q.error }
}

function Editor({
  draft,
  setDraft,
  impact,
  currency,
  saving,
  saveError,
  valid,
  onSave,
  onCancel,
  onDelete,
  locked = false,
  apertureOnly = false,
  copy = null,
}: {
  draft: Draft
  setDraft: (fn: (d: Draft | null) => Draft | null) => void
  impact: ReturnType<typeof useImpact>
  currency: string
  saving: boolean
  saveError: unknown
  valid: boolean
  onSave: () => void
  onCancel: () => void
  onDelete: () => void
  /** a TeslaMate geofence while the TeslaMateApi refuses writes: shown, not editable */
  locked?: boolean
  /** Aperture-only geofence in a synced mirror */
  apertureOnly?: boolean
  /** "Copy to TeslaMate" (synced mirror, Aperture-only geofence) */
  copy?: { pending: boolean; error: unknown; run: () => void } | null
}) {
  // Locked (TeslaMate refuses writes): nothing changes, even from controls a fieldset can't disable (sliders).
  const set = (patch: Partial<Draft>) => {
    if (!locked) setDraft((d) => (d ? { ...d, ...patch } : d))
  }
  const i = impact.data
  return (
    <Card className="space-y-5 p-4 sm:p-6">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <div className="text-[21px] font-semibold tracking-[-0.015em]">{locked ? 'Geofence' : draft.id != null ? 'Edit geofence' : 'New geofence'}</div>
          {apertureOnly ? <Badge tone="neutral">Aperture only</Badge> : null}
        </div>
        <button type="button" onClick={onCancel} className="rounded-lg p-1 text-muted hover:bg-sunken hover:text-fg" aria-label="Close editor">
          <Xmark className="size-4" />
        </button>
      </div>
      <fieldset disabled={locked} className="m-0 min-w-0 space-y-5 border-0 p-0">
      <div>
        <Label htmlFor="gf-name">Name</Label>
        <Input id="gf-name" value={draft.name} placeholder="e.g. Home" onChange={(e) => set({ name: e.target.value })} />
      </div>
      <div>
        <div className="mb-1.5 flex justify-between text-xs font-medium text-muted">
          <span>Radius</span>
          <span className="tabular">{num(draft.radius)} m</span>
        </div>
        <Slider min={10} max={1000} step={5} value={[Math.min(1000, draft.radius)]} onValueChange={([v]) => set({ radius: v })} aria-label="Radius" />
      </div>
      <PricingSection
        mode={draft.pricing}
        onModeChange={(m) =>
          set({ pricing: m, ...(m === 'schedule' && isAlwaysFree(draft.schedule) ? { schedule: defaultSchedule(draft.cost_per_unit) } : {}) })
        }
        schedule={draft.schedule}
        onScheduleChange={(s) => set({ schedule: s })}
        flat={{ billing_type: draft.billing_type, cost_per_unit: draft.cost_per_unit, session_fee: draft.session_fee }}
        onFlatChange={(p) => set(p)}
        currency={currency}
      />
      </fieldset>

      {locked ? null : (
      <div className="rounded-lg bg-inset p-4 text-xs">
        <div className="mb-2 flex items-center gap-1.5 font-medium text-muted">
          Impact preview {impact.loading ? <SystemRestart className="size-3 animate-spin" /> : null}
        </div>
        {impact.error ? (
          <div className="text-danger">{(impact.error as Error).message}</div>
        ) : i ? (
          <div className="space-y-2">
            <div className="grid grid-cols-3 gap-2 text-center">
              <ImpactNum label="charges" value={i.charges_matched} />
              <ImpactNum label="drive starts" value={i.drives_start_matched} />
              <ImpactNum label="drive ends" value={i.drives_end_matched} />
            </div>
            {i.overlaps.length ? (
              <div className="flex items-start gap-1.5 text-warn">
                <WarningTriangle className="mt-0.5 size-3.5 shrink-0" />
                <span>Overlaps {i.overlaps.map((o) => o.name).join(', ')}</span>
              </div>
            ) : null}
            {i.charges_cost_recalculable ? <div className="text-muted">{i.charges_cost_recalculable} past charges inside can have their cost recalculated after saving.</div> : null}
          </div>
        ) : (
          <div className="text-subtle">Calculating…</div>
        )}
      </div>
      )}

      {locked ? (
        <ViewOnlyNote>{READ_ONLY_HINT}</ViewOnlyNote>
      ) : (
      <>
      {saveError ? <div className="text-xs text-danger">{(saveError as Error).message}</div> : null}
      {copy?.error ? <div className="text-xs text-danger">{(copy.error as Error).message}</div> : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={onSave} disabled={!valid || saving}>
          <FloppyDisk /> {saving ? 'Saving…' : 'Save'}
        </Button>
        {copy ? (
          <Button variant="secondary" onClick={copy.run} disabled={copy.pending || saving} title="Create this geofence in TeslaMate too">
            <CloudUpload /> {copy.pending ? 'Copying…' : 'Copy to TeslaMate'}
          </Button>
        ) : null}
        {draft.id != null ? (
          <Button variant="ghost" className="ml-auto text-danger hover:text-danger" onClick={onDelete}>
            <Trash /> Delete
          </Button>
        ) : null}
      </div>
      </>
      )}
    </Card>
  )
}

function ImpactNum({ label, value }: { label: string; value: number }) {
  return (
    <div className="rounded-[10px] bg-elev px-2 py-2">
      <div className="text-base font-semibold tabular">{value}</div>
      <div className="text-[10px] text-subtle">{label}</div>
    </div>
  )
}

interface RecalcTarget {
  id: number
  name: string
  count: number
  schedule: boolean
}

function RecalcDialog({ target, onClose, currency }: { target: RecalcTarget | null; onClose: () => void; currency: string }) {
  const [onlyEmpty, setOnlyEmpty] = useState(!target?.schedule)
  const [overwriteManual, setOverwriteManual] = useState(false)
  const [preview, setPreview] = useState<RecalcResult | null>(null)
  const [done, setDone] = useState<RecalcResult | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const run = async (dry: boolean) => {
    if (!target) return
    setBusy(true)
    setError(null)
    try {
      const r = await api.recalculateCosts(target.id, { dry_run: dry, only_empty: onlyEmpty, overwrite_manual: overwriteManual })
      if (dry) setPreview(r)
      else setDone(r)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed')
    } finally {
      setBusy(false)
    }
  }
  const r = done ?? preview
  return (
    <Dialog
      open={target != null}
      onOpenChange={(o) => !o && onClose()}
      title={`Recalculate costs of ${target?.count ?? 0} past charges?`}
      description={target?.schedule ? `Price sessions inside “${target?.name}” with its schedule: each kWh at the rate in force when it was added.` : `Apply “${target?.name}”’s tariff to charging sessions inside it.`}
    >
      <div className="space-y-4">
        <AnimatedTabs
          size="sm"
          ariaLabel="Which charges"
          value={onlyEmpty ? 'empty' : 'all'}
          onChange={(v) => {
            setOnlyEmpty(v === 'empty')
            setPreview(null)
          }}
          options={[
            { value: 'empty', label: 'Only charges without a cost' },
            { value: 'all', label: 'All charges inside' },
          ]}
        />
        {!onlyEmpty ? (
          <label className="flex items-center justify-between gap-3 text-sm">
            <span>
              Overwrite manual costs
              <span className="block text-xs text-muted">Costs you typed in stay unless this is on.</span>
            </span>
            <Switch
              checked={overwriteManual}
              onCheckedChange={(v) => {
                setOverwriteManual(v)
                setPreview(null)
              }}
              aria-label="Overwrite manual costs"
            />
          </label>
        ) : null}
        {r ? (
          <div className="rounded-lg bg-inset p-4 text-sm">
            <div className="flex flex-wrap items-center gap-2">
              {done ? <Badge tone="ok">Applied</Badge> : <Badge tone="accent">Preview</Badge>}
              <span>{r.charges_updated} charges</span>
              {r.mode === 'schedule' ? <Badge tone="neutral">Schedule</Badge> : null}
              {r.skipped_manual ? <span className="text-xs text-muted">· {r.skipped_manual} manual kept</span> : null}
            </div>
            <div className="mt-2 flex items-baseline gap-2 tabular">
              <span className="text-muted line-through">{money(r.total_cost_before, currency)}</span>
              <span>→</span>
              <span className="text-lg font-semibold">{money(r.total_cost_after, currency)}</span>
            </div>
            {r.sample.length ? (
              <ul className="mt-3 max-h-56 space-y-2 overflow-y-auto text-xs tabular">
                {r.sample.map((s) => (
                  <li key={s.charge_id} className="space-y-1">
                    <div className="flex justify-between gap-2">
                      <span className="text-muted">{shortDate(s.start_date)}</span>
                      <span>
                        <span className="text-muted">{money(s.before, currency)}</span> → <span className="font-medium">{money(s.after, currency)}</span>
                      </span>
                    </div>
                    {s.segments?.length ? <SegmentBar segments={s.segments as CostSegment[]} currency={currency} compact /> : null}
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
        ) : null}
        {preview && !done && preview.charges_updated === 0 && onlyEmpty ? <div className="text-xs text-muted">Every charge here already has a cost. Choose “All charges inside” to overwrite them.</div> : null}
        {error ? <div className="text-sm text-danger">{error}</div> : null}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            {done ? 'Close' : 'Not now'}
          </Button>
          {!done ? (
            preview ? (
              <Button onClick={() => run(false)} disabled={busy || preview.charges_updated === 0}>
                <Calculator /> {busy ? 'Applying…' : `Apply to ${preview.charges_updated}`}
              </Button>
            ) : (
              <Button variant="secondary" onClick={() => run(true)} disabled={busy}>
                <Calculator /> {busy ? 'Calculating…' : 'Preview changes'}
              </Button>
            )
          ) : null}
        </div>
      </div>
    </Dialog>
  )
}
