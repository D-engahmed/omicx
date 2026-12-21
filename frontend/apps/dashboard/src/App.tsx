import type { DataRouter } from 'react-router';
import { RouterProvider } from 'react-router/dom';

interface AppProps {
  router: DataRouter;
}

export function App({ router }: AppProps) {
  return <RouterProvider router={router} />;
}
