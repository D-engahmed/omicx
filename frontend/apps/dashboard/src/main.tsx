import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { createBrowserRouter, RouterProvider } from 'react-router';
import { App } from './App';
import './styles.css';

const router = createBrowserRouter([
  {
    path: '/',
    element: <App />,
  },
]);

const rootElement = document.getElementById('root');

if (!rootElement) {
  throw new Error('Dashboard root element is missing');
}

createRoot(rootElement).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
