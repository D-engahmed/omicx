import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from './App';
import i18n from './i18n';

describe('OMICX Website Chat foundation shell', () => {
  afterEach(async () => {
    await i18n.changeLanguage('en');
    document.documentElement.lang = 'en';
    document.documentElement.dir = 'ltr';
    document.title = 'OMICX Website Chat';
  });

  it('renders in English with LTR document metadata by default', async () => {
    render(<App />);

    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
      'Chat with our team — foundation preview',
    );
    expect(screen.getByRole('button', { name: 'English' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'العربية' })).toHaveAttribute(
      'aria-pressed',
      'false',
    );

    await waitFor(() => {
      expect(document.documentElement).toHaveAttribute('lang', 'en');
      expect(document.documentElement).toHaveAttribute('dir', 'ltr');
      expect(document.title).toBe('OMICX · Website Chat');
    });
  });

  it('switches to Arabic and updates document language and RTL direction', async () => {
    render(<App />);

    fireEvent.click(screen.getByRole('button', { name: 'العربية' }));

    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('معاينة الأساس');
      expect(document.documentElement).toHaveAttribute('lang', 'ar');
      expect(document.documentElement).toHaveAttribute('dir', 'rtl');
      expect(document.title).toBe('OMICX · دردشة الموقع');
    });

    expect(screen.getByRole('button', { name: 'العربية' })).toHaveAttribute('aria-pressed', 'true');
  });
});
