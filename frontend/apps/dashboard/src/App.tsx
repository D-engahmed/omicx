import { RouterProvider } from 'react-router';
import { createDashboardRouter } from './router';

const router = createDashboardRouter();

export function App() {
  return <RouterProvider router={router} />;
}
