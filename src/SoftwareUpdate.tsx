import { Channel, invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState } from 'react'
import { Button, Modal } from './ui'

type UpdaterInfo = { version: string; enabled: boolean }
type Release = { version: string; notes: string | null }
type Progress = { received: number; total: number | null }

type UpdateState =
  | { phase: 'idle'; error?: string }
  | { phase: 'checking' }
  | { phase: 'current' }
  | { phase: 'available'; release: Release; collapsed?: boolean; error?: string }
  | { phase: 'downloading'; release: Release; progress: Progress }
  | { phase: 'ready'; release: Release; collapsed?: boolean; error?: string }
  | { phase: 'installing'; release: Release }

const CHECK_TIME_KEY = 'plutus.update.lastChecked'

function readLastCheck(): Date | null {
  const saved = localStorage.getItem(CHECK_TIME_KEY)
  if (!saved) return null
  const date = new Date(saved)
  return Number.isFinite(date.getTime()) ? date : null
}

export function useSoftwareUpdate() {
  const [info, setInfo] = useState<UpdaterInfo | null>(null)
  const [state, setState] = useState<UpdateState>({ phase: 'idle' })
  const [lastCheck, setLastCheck] = useState(readLastCheck)
  const busy = useRef(false)

  const check = useCallback(async () => {
    if (busy.current) return
    busy.current = true
    setState({ phase: 'checking' })
    const now = new Date()
    setLastCheck(now)
    localStorage.setItem(CHECK_TIME_KEY, now.toISOString())
    try {
      const release = await invoke<Release | null>('check_for_update')
      setState(release ? { phase: 'available', release } : { phase: 'current' })
    } catch (error) {
      setState({ phase: 'idle', error: '检查更新失败。' + String(error) })
    } finally {
      busy.current = false
    }
  }, [])

  useEffect(() => {
    let active = true
    void invoke<UpdaterInfo | null>('get_updater_info').then(updater => {
      if (!active) return
      setInfo(updater)
      if (updater?.enabled && readLastCheck()?.toDateString() !== new Date().toDateString()) {
        void check()
      }
    }).catch(() => {})
    return () => { active = false }
  }, [check])

  async function download() {
    if (busy.current || state.phase !== 'available') return
    const { release } = state
    busy.current = true
    setState({ phase: 'downloading', release, progress: { received: 0, total: null } })
    try {
      const onProgress = new Channel<Progress>(progress => {
        setState(previous => previous.phase === 'downloading' ? { ...previous, progress } : previous)
      })
      await invoke('download_update', { onProgress })
      setState({ phase: 'ready', release })
    } catch (error) {
      setState({ phase: 'available', release, error: '下载或验证失败。' + String(error) })
    } finally {
      busy.current = false
    }
  }

  async function install() {
    if (busy.current || state.phase !== 'ready' || document.querySelector('dialog[open]')) return
    const { release } = state
    busy.current = true
    setState({ phase: 'installing', release })
    try {
      await invoke('install_update')
    } catch (error) {
      busy.current = false
      setState({ phase: 'ready', release, error: '安装更新失败。' + String(error) })
    }
  }

  function collapse(collapsed: boolean) {
    setState(previous => previous.phase === 'available' || previous.phase === 'ready'
      ? { ...previous, collapsed }
      : previous)
  }

  return { info, state, lastCheck, check, download, install, collapse }
}

const byteFormat = new Intl.NumberFormat('zh-CN', {
  style: 'unit',
  unit: 'megabyte',
  unitDisplay: 'short',
  maximumFractionDigits: 1,
})

export default function SoftwareUpdate({ update, installationBusy }: {
  update: ReturnType<typeof useSoftwareUpdate>
  installationBusy: boolean
}) {
  const { info, state, lastCheck, check, download, install, collapse } = update
  if (!info) return null
  const canCheck = info.enabled && !['checking', 'downloading', 'installing'].includes(state.phase)
  const updateReady = state.phase === 'ready'
  return <section className="card software-update" aria-labelledby="software-update-heading">
    <div className="spread">
      <h2 id="software-update-heading">软件更新</h2>
      {info.enabled && <Button variant="outline" disabled={!canCheck} onClick={check}>检查更新</Button>}
    </div>
    <p>当前版本 {info.version}</p>
    {info.enabled
      ? <p className="muted">上次检查 {lastCheck ? lastCheck.toLocaleString('zh-CN') : '尚未检查'}</p>
      : <p className="muted">此版本未配置在线更新。</p>}
    {state.phase === 'checking' && <p role="status">正在检查更新…</p>}
    {state.phase === 'current' && <p role="status">已是最新版本。</p>}
    {'error' in state && state.error && <p role="alert">{state.error}</p>}
    {(state.phase === 'available' || state.phase === 'ready') && <>
      <p role="status">{updateReady ? '更新已下载并验证' : '发现新版本'} {state.release.version}</p>
      {state.collapsed
        ? <Button variant="outline" onClick={() => collapse(false)}>{updateReady ? '查看安装选项' : '查看更新'}</Button>
        : <>
          {state.release.notes && <div className="update-notes">{state.release.notes}</div>}
          <div className="actions">
            {state.phase === 'ready'
              ? <Button disabled={installationBusy} onClick={install}>安装并重启</Button>
              : <Button onClick={download}>下载更新</Button>}
            <Button variant="ghost" onClick={() => collapse(true)}>稍后</Button>
          </div>
          {updateReady && installationBusy && <p className="muted">账本操作完成后可安装。</p>}
        </>}
    </>}
    {state.phase === 'downloading' && <div>
      <p role="status">正在下载 {state.release.version} · {byteFormat.format(state.progress.received / 1_000_000)}</p>
      <progress
        aria-label="下载进度"
        max={state.progress.total && state.progress.total > 0 ? state.progress.total : undefined}
        value={state.progress.total && state.progress.total > 0 ? state.progress.received : undefined}
      />
    </div>}
    {state.phase === 'installing' && <Modal title="正在安装更新" onClose={() => {}}>
      <p role="status">Plutus 正在安装 {state.release.version}，完成后将重新打开。</p>
    </Modal>}
  </section>
}
