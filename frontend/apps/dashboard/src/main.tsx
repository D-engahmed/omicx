import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { createDashboardRouter } from './router';
import './styles.css';

const rootElement = document.getElementById('root');

if (!rootElement) {
  throw new Error('Dashboard root element is missing');
}

createRoot(rootElement).render(
  <StrictMode>
    <App router={createDashboardRouter()} />
  </StrictMode>,
);
