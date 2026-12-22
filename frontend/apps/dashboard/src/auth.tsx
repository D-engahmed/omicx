import type { AccountSummary, MembershipSummary, Permission } from '@omicx/api-client';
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

type AuthStatus = 'loading' | 'anonymous' | 'authenticated' | 'unavailable';

export interface AuthState {
  status: AuthStatus;
  account: AccountSummary | null;
  membership: MembershipSummary | null;
  permissions: Permission[];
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
  permissions: [],
  sessionError: null,
};

function sessionErrorMessage(error: unknown): string {
  if (error instanceof ApiClientError) {
    if (error.status === 0) {
      return error.message;
    }
    if (error.status === 503 || error.status >= 500) {
      return 'Session restoration is temporarily unavailable. Check your connection and try again.';
    }
    return 'We could not restore your session. Please try again.';
  }
  return 'Session restoration is temporarily unavailable. Check your connection and try again.';
}

const loadingState: AuthState = {
  status: 'loading',
  account: null,
  membership: null,
  permissions: [],
  sessionError: null,
};

function unavailableState(message: string): AuthState {
  return {
    status: 'unavailable',
    account: null,
    membership: null,
    permissions: [],
    sessionError: message,
  };
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AuthState>(loadingState);
  const stateRef = useRef<AuthState>(loadingState);
  const restoreStarted = useRef(false);

  const updateState = useCallback(
    (update: AuthState | ((current: AuthState) => AuthState)): AuthState => {
      const next = typeof update === 'function' ? update(stateRef.current) : update;
      stateRef.current = next;
      setState(next);
      return next;
    },
    [],
  );

  const refresh = useCallback(async (): Promise<AuthState> => {
    try {
      const me = await getCurrentAccount();
      return updateState({
        status: 'authenticated',
        account: me.account,
        membership: me.membership ?? null,
        permissions: me.permissions ?? [],
        sessionError: null,
      });
    } catch (error) {
      // Only an explicit HTTP 401 proves the session is unauthenticated.
      // Network errors, 503s, and other temporary failures must never turn
      // an existing authenticated session into an anonymous redirect.
      if (error instanceof ApiClientError && error.status === 401) {
        return updateState(anonymousState);
      }
      const message = sessionErrorMessage(error);
      const current = stateRef.current;
      const next =
        current.status === 'authenticated'
          ? { ...current, sessionError: message }
          : unavailableState(message);
      return updateState(next);
    }
  }, [updateState]);

  useEffect(() => {
    if (restoreStarted.current) {
      return;
    }
    restoreStarted.current = true;
    void refresh();
  }, [refresh]);

  const signIn = useCallback(
    async (email: string, password: string): Promise<AuthState> => {
      await loginRequest({ email, password });
      const me = await getCurrentAccount();
      return updateState({
        status: 'authenticated',
        account: me.account,
        membership: me.membership ?? null,
        permissions: me.permissions ?? [],
        sessionError: null,
      });
    },
    [updateState],
  );

  const signOut = useCallback(async () => {
    await logoutRequest();
    updateState(anonymousState);
  }, [updateState]);

  const setMembership = useCallback(
    (membership: MembershipSummary) => {
      updateState((current) => {
        if (current.status !== 'authenticated' || current.account === null) {
          return current;
        }
        return { ...current, membership };
      });
    },
    [updateState],
  );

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
