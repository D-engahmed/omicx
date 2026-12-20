import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from './App';

describe('OMICX dashboard foundation shell', () => {
  it('renders the real shell without fetching product data', () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);

    render(<App />);

    expect(screen.getByRole('heading', { level: 1, name: 'OMICX' })).toBeInTheDocument();
    expect(screen.getByText('Staff dashboard shell')).toBeInTheDocument();
    expect(screen.getByText('No product data loaded')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /API contract \(OpenAPI\)/i })).toHaveAttribute(
      'href',
      '/api/v1/openapi.json',
    );
    expect(fetchMock).not.toHaveBeenCalled();

    vi.unstubAllGlobals();
  });
});
