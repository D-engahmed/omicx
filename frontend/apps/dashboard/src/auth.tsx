import type { AccountSummary, MembershipSummary } from '@omicx/api-client';
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  ApiClientError,
  getCurrentAccount,
  login as loginRequest,
  logout as logoutRequest,
} from './api';

type AuthStatus = 'loading' | 'anonymous' | 'authenticated';

export interface AuthState {
  status: AuthStatus;
  account: AccountSummary | null;
  membership: MembershipSummary | null;
  sessionError: string | null;
}

interface AuthContextValue {
  state: AuthState;
  signIn: (email: string, password: string) => Promise<AuthState>;
  signOut: () => Promise<void>;
  refresh: () => Promise<AuthState>;
  setMembership: (membership: MembershipSummary) => void;
}

const AuthContext = createContext<AuthContextValue | null>(null);

const anonymousState: AuthState = {
  status: 'anonymous',
  account: null,
  membership: null,
  sessionError: null,
};

function sessionErrorMessage(error: unknown): string {
  if (error instanceof ApiClientError) {
    if (error.status === 0) {
      return error.message;
    }
    if (error.status === 503) {
      return 'Session restoration is temporarily unavailable. Please try again shortly.';
    }
    return 'We could not restore your session. Please sign in again.';
  }
  return 'We could not restore your session. Please sign in again.';
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AuthState>({
    status: 'loading',
    account: null,
    membership: null,
    sessionError: null,
  });
  const restoreStarted = useRef(false);

  const refresh = useCallback(async (): Promise<AuthState> => {
    try {
      const me = await getCurrentAccount();
      const next: AuthState = {
        status: 'authenticated',
        account: me.account,
        membership: me.membership ?? null,
        sessionError: null,
      };
      setState(next);
      return next;
    } catch (error) {
      const next: AuthState =
        error instanceof ApiClientError && error.status === 401
          ? anonymousState
          : {
              ...anonymousState,
              sessionError: sessionErrorMessage(error),
            };
      setState(next);
      return next;
    }
  }, []);

  useEffect(() => {
    if (restoreStarted.current) {
      return;
    }
    restoreStarted.current = true;
    void refresh();
  }, [refresh]);

  const signIn = useCallback(async (email: string, password: string): Promise<AuthState> => {
    await loginRequest({ email, password });
    const me = await getCurrentAccount();
    const next: AuthState = {
      status: 'authenticated',
      account: me.account,
      membership: me.membership ?? null,
      sessionError: null,
    };
    setState(next);
    return next;
  }, []);

  const signOut = useCallback(async () => {
    await logoutRequest();
    setState(anonymousState);
  }, []);

  const setMembership = useCallback((membership: MembershipSummary) => {
    setState((current) => {
      if (current.status !== 'authenticated' || current.account === null) {
        return current;
      }
      return { ...current, membership };
    });
  }, []);

  const value = useMemo<AuthContextValue>(
    () => ({ state, signIn, signOut, refresh, setMembership }),
    [refresh, setMembership, signIn, signOut, state],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const context = useContext(AuthContext);
  if (context === null) {
    throw new Error('useAuth must be used inside AuthProvider');
  }
  return context;
}
