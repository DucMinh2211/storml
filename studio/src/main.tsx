import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import './styles.css'
import './mobile.css'
import { App } from './App'
import { MobileApp } from './MobileApp'

function Root() {
  const [override, setOverride] = useState<'auto' | 'mobile' | 'desktop'>(() => {
    const p = new URLSearchParams(window.location.search).get('mode')
    return p === 'mobile' ? 'mobile' : p === 'desktop' ? 'desktop' : 'auto'
  })
  const [narrow, setNarrow] = useState(() => window.matchMedia('(max-width: 768px)').matches)

  useEffect(() => {
    const mq = window.matchMedia('(max-width: 768px)')
    const onChange = (e: MediaQueryListEvent) => setNarrow(e.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [])

  const isMobile = override === 'mobile' || (override === 'auto' && narrow)
  if (isMobile) {
    return <MobileApp onSwitchDesktop={() => setOverride('desktop')} />
  }
  return <App onSwitchMobile={() => setOverride('mobile')} />
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
)
