import { mount } from 'svelte';
import './styles/tokens.css';
import './styles/base.css';
import App from './App.svelte';

// Detect HA Ingress / iframe embedding so iOS WKWebView does not double-pad safe areas.
try {
  const embedded =
    window.self !== window.top ||
    location.pathname.includes('/api/hassio_ingress/') ||
    document.baseURI.includes('/api/hassio_ingress/');
  if (embedded) {
    document.documentElement.dataset.embedded = 'true';
  }
} catch {
  document.documentElement.dataset.embedded = 'true';
}

const target = document.getElementById('app');
if (target) {
  mount(App, { target });
}

if ('serviceWorker' in navigator && window.isSecureContext) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('./sw.js').catch(() => {
      // Service workers are optional (e.g. WKWebView / HTTP LAN)
    });
  });
}
