import * as D from '@radix-ui/react-dialog'
import { Link } from '@tanstack/react-router'
import { ArrowUp, Check, Edit, Flash, Square, SystemRestart, WarningCircle, Xmark } from 'iconoir-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { qk, useAiSettings, useProposalAction } from '@/api/queries'
import type { AiProposal } from '@/api/types'
import { ApiError, api } from '@/api/client'
import { useApp } from '@/hooks/app'
import { applyEvent, newAssistantTurn, replaceProposal, streamChat, type ChatTurn } from '@/lib/aiStream'
import { cn } from '@/lib/utils'
import { IonMark, type IonState } from './IonMark'
import { MessageText } from './MessageText'
import { ProposalCard } from './ProposalCard'
import { useAsk } from './ask-context'
import { ViewOnlyNote, useViewOnly } from '@/components/common/ViewOnly'

export const SUGGESTED_PROMPTS = [
  'What did charging cost me last month?',
  'Which drives were least efficient and why?',
  'Find charging sessions without a price and propose fixes',
  'How healthy is my battery?',
]

function ToolChip({ label, ok }: { label: string; ok: boolean | null }) {
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-elev px-2 py-0.5 text-[11px] text-muted" data-tool-chip>
      {ok === null ? <SystemRestart className="size-3 animate-spin" /> : ok ? <Check className="size-3 text-ok" /> : <WarningCircle className="size-3 text-warn" />}
      used tool: {label}
    </span>
  )
}

export function AssistantBubble({
  turn,
  currency,
  busyId,
  errors,
  onAction,
  readOnly = false,
}: {
  turn: ChatTurn
  currency: string
  busyId: string | null
  errors: Record<string, string>
  onAction: (p: AiProposal, a: 'apply' | 'dismiss' | 'undo') => void
  readOnly?: boolean
}) {
  return (
    <div className="space-y-2.5" data-turn="assistant">
      {turn.tools.length ? (
        <div className="flex flex-wrap gap-1.5">
          {turn.tools.map((t) => (
            <ToolChip key={t.id} label={t.label} ok={t.ok} />
          ))}
        </div>
      ) : null}
      {turn.text ? <MessageText text={turn.text} /> : turn.streaming && !turn.tools.length ? <div className="text-sm text-subtle">Thinking…</div> : null}
      {turn.proposals.map((p) => (
        <ProposalCard key={p.id} proposal={p} currency={currency} busy={busyId === p.id} error={errors[p.id] ?? null} onAction={(a) => onAction(p, a)} readOnly={readOnly} />
      ))}
      {turn.notices.map((n, i) => (
        <div key={i} className="text-xs text-subtle">
          {n}
        </div>
      ))}
      {turn.error ? (
        <div className="rounded-[12px] bg-danger/10 px-3 py-2 text-sm text-danger" role="alert">
          {turn.error.message}
        </div>
      ) : null}
    </div>
  )
}

/** "Ask Ion": Apple-style side sheet chat (full screen on phones). */
export function AskSheet() {
  const { open, setOpen, takePendingPrompt, pendingPrompt } = useAsk()
  const { carId, units } = useApp()
  const settings = useAiSettings()
  const [turns, setTurns] = useState<ChatTurn[]>([])
  const [conversationId, setConversationId] = useState<string | null>(null)
  const [input, setInput] = useState('')
  const [streaming, setStreaming] = useState(false)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [errors, setErrors] = useState<Record<string, string>>({})
  const abort = useRef<AbortController | null>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const action = useProposalAction()
  // Only while the sheet is open: is Ion history saved (needs the encryption master key)?
  const security = useQuery({ queryKey: qk.security, queryFn: api.security, staleTime: 30_000, enabled: open })
  const noHistory = security.data?.encryption?.ion_history === false
  // View-only mode: the backend refuses POST /ai/chat and proposal actions, so the composer is replaced by a note.
  const viewOnly = useViewOnly()

  const s = settings.data
  const provider = s?.providers.find((p) => p.id === s.provider)
  const ready = !!s?.enabled && (!provider?.key_required || !!provider?.key.configured) && (s.provider !== 'local' || !!s.local_url)
  const last = turns[turns.length - 1]
  const ionState: IonState = streaming ? (last?.tools.some((t) => t.ok === null) ? 'tool' : 'thinking') : 'idle'

  useEffect(() => {
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight })
  }, [turns])

  const send = useCallback(
    async (text: string) => {
      const message = text.trim()
      if (!message || streaming || viewOnly) return
      setInput('')
      const userTurn: ChatTurn = { ...newAssistantTurn(`u${Date.now()}`), role: 'user', text: message, streaming: false }
      const id = `a${Date.now()}`
      setTurns((t) => [...t, userTurn, newAssistantTurn(id)])
      setStreaming(true)
      const ctl = new AbortController()
      abort.current = ctl
      const update = (fn: (t: ChatTurn) => ChatTurn) => setTurns((ts) => ts.map((t) => (t.id === id ? fn(t) : t)))
      try {
        let tz: string | null = null
        try {
          tz = Intl.DateTimeFormat().resolvedOptions().timeZone
        } catch {
          tz = null
        }
        await streamChat(
          { conversation_id: conversationId, message, car_id: carId ?? null, timezone: tz },
          (e) => {
            if (e.type === 'conversation') setConversationId(e.conversation_id)
            update((t) => applyEvent(t, e))
          },
          { signal: ctl.signal },
        )
        update((t) => ({ ...t, streaming: false }))
      } catch (e) {
        const msg = e instanceof ApiError ? e.message : ctl.signal.aborted ? 'Stopped.' : 'Ion could not be reached.'
        update((t) => ({ ...t, streaming: false, error: { code: e instanceof ApiError ? e.code : 'network', message: msg } }))
      } finally {
        setStreaming(false)
        abort.current = null
        void settings.refetch()
      }
    },
    [carId, conversationId, settings, streaming, viewOnly],
  )

  // A prompt handed over by the ⌘K palette / suggested chips.
  useEffect(() => {
    if (open && pendingPrompt && ready) {
      const p = takePendingPrompt()
      if (p) void send(p)
    }
  }, [open, pendingPrompt, ready, send, takePendingPrompt])

  const onAction = (p: AiProposal, a: 'apply' | 'dismiss' | 'undo') => {
    setBusyId(p.id)
    setErrors((e) => ({ ...e, [p.id]: '' }))
    action.mutate(
      { id: p.id, action: a },
      {
        onSuccess: (np) => setTurns((ts) => replaceProposal(ts, np)),
        onError: (err) => setErrors((e) => ({ ...e, [p.id]: (err as Error).message })),
        onSettled: () => setBusyId(null),
      },
    )
  }

  const newChat = () => {
    abort.current?.abort()
    setTurns([])
    setConversationId(null)
    setErrors({})
  }

  return (
    <D.Root open={open} onOpenChange={setOpen}>
      <D.Portal>
        <D.Overlay className="fixed inset-0 z-50 bg-black/20" />
        <D.Content
          className="fixed inset-y-0 right-0 z-50 flex w-full flex-col bg-bg shadow-pop focus:outline-none sm:inset-y-3 sm:right-3 sm:w-[440px] sm:rounded-[22px] sm:border sm:border-line"
          data-ask-sheet
        >
          <div className="flex items-center gap-3 border-b border-line px-5 py-3.5">
            <IonMark state={ionState} size={30} />
            <div className="min-w-0 flex-1">
              <D.Title className="text-[17px] font-semibold tracking-[-0.01em]">Ion</D.Title>
              <D.Description className="truncate text-xs text-muted">
                {provider ? `${provider.label} · ${provider.models.find((m) => m.id === s?.model)?.label ?? s?.model}` : 'Your TeslaMate assistant'}
              </D.Description>
            </div>
            <button type="button" onClick={newChat} className="grid size-8 place-items-center rounded-full text-muted hover:bg-sunken hover:text-fg" aria-label="New chat" title="New chat">
              <Edit className="size-4" />
            </button>
            <D.Close className="grid size-8 place-items-center rounded-full bg-sunken text-muted hover:text-fg" aria-label="Close">
              <Xmark className="size-4" />
            </D.Close>
          </div>

          <div ref={scroller} className="flex-1 space-y-5 overflow-y-auto px-5 py-5">
            {!s ? null : !ready ? (
              <div className="mt-10 text-center">
                <IonMark size={56} className="mx-auto" />
                <div className="mt-4 text-[19px] font-semibold">Set up Ion</div>
                <p className="mx-auto mt-1 max-w-[300px] text-sm text-muted">
                  {!s.enabled ? 'Turn on Ion and choose an AI provider in Settings.' : 'Set an API key on the server (Settings → Ion shows which one) or use a local model server.'}
                </p>
                <Link to="/settings/$section" params={{ section: 'ion' }} onClick={() => setOpen(false)} className="mt-4 inline-flex text-sm text-link hover:underline">
                  Open Settings
                </Link>
              </div>
            ) : turns.length === 0 ? (
              <div className="pt-6">
                <IonMark size={48} />
                <div className="mt-4 text-[24px] font-semibold leading-tight tracking-[-0.02em]">Hi, I’m Ion <Flash className="inline-block size-[22px] -translate-y-px align-baseline text-accent" aria-hidden /></div>
                <p className="mt-1 text-[15px] text-muted">Ask about your drives, charging and costs. I can propose fixes; you approve them.</p>
                {viewOnly ? null : <div className="mt-5 flex flex-col items-start gap-2">
                  {SUGGESTED_PROMPTS.map((p) => (
                    <button key={p} type="button" onClick={() => void send(p)} className="rounded-full bg-elev px-3.5 py-2 text-left text-sm hover:bg-elev-hover" data-suggested>
                      {p}
                    </button>
                  ))}
                </div>}
              </div>
            ) : (
              turns.map((t) =>
                t.role === 'user' ? (
                  <div key={t.id} className="flex justify-end" data-turn="user">
                    <div className="max-w-[85%] rounded-[18px] rounded-br-[6px] bg-accent px-3.5 py-2 text-[15px] text-accent-fg">{t.text}</div>
                  </div>
                ) : (
                  <AssistantBubble key={t.id} turn={t} currency={units.currency} busyId={busyId} errors={errors} onAction={onAction} readOnly={viewOnly} />
                ),
              )
            )}
          </div>

          {viewOnly ? (
            <div className="border-t border-line px-5 py-4" data-ion-view-only>
              <ViewOnlyNote>Chat is off in view-only mode.</ViewOnlyNote>
            </div>
          ) : (
          <form
            className="border-t border-line p-3"
            onSubmit={(e) => {
              e.preventDefault()
              void send(input)
            }}
          >
            <div className="flex items-end gap-2 rounded-[20px] bg-elev px-3 py-2">
              <textarea
                value={input}
                onChange={(e) => setInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault()
                    void send(input)
                  }
                }}
                rows={1}
                maxLength={4000}
                disabled={!ready}
                placeholder={ready ? 'Ask Ion…' : 'Ion is not set up'}
                aria-label="Message Ion"
                className="max-h-32 min-h-[24px] flex-1 resize-none bg-transparent py-1 text-[15px] outline-none placeholder:text-subtle"
              />
              {streaming ? (
                <button type="button" onClick={() => abort.current?.abort()} className="grid size-8 place-items-center rounded-full bg-fg text-bg" aria-label="Stop">
                  <Square className="size-3.5" fill="currentColor" />
                </button>
              ) : (
                <button
                  type="submit"
                  disabled={!ready || !input.trim()}
                  className={cn('grid size-8 place-items-center rounded-full bg-accent text-accent-fg transition-opacity disabled:opacity-30')}
                  aria-label="Send"
                >
                  <ArrowUp className="size-4" />
                </button>
              )}
            </div>
            <div className="mt-1.5 px-2 text-[11px] text-subtle">Ion proposes changes; nothing is saved until you tap Apply.</div>
            {noHistory ? (
              <div className="mt-0.5 px-2 text-[11px] text-subtle" data-no-history>
                History isn't saved: no encryption key
              </div>
            ) : null}
          </form>
          )}
        </D.Content>
      </D.Portal>
    </D.Root>
  )
}

/** Floating "Ask Ion" pill (bottom right; above the tab bar on phones). */
export function AskButton() {
  const { open, ask } = useAsk()
  if (open) return null
  return (
    <button
      type="button"
      onClick={() => ask()}
      className="fixed bottom-[calc(env(safe-area-inset-bottom)+76px)] right-4 z-40 inline-flex items-center gap-2 rounded-full border border-line bg-bg/90 py-2 pl-2.5 pr-4 text-[15px] font-medium shadow-pop backdrop-blur-xl transition-transform hover:scale-[1.03] md:bottom-6 md:right-6"
      aria-label="Ask Ion"
      data-ask-button
    >
      <IonMark size={26} />
      Ask Ion
    </button>
  )
}
