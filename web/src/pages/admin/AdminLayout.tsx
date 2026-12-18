import { useEffect, useState } from 'react';
import { NavLink, Outlet, useNavigate } from 'react-router-dom';
import { api, ApiError } from '../../api';
import { Brand } from '../../components/Brand';
import type { User } from '../../types';

export function AdminLayout() {
  const navigate = useNavigate();
  const [user, setUser] = useState<User | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    api
      .get<{ user: User }>('/admin/me', true)
      .then((res) => setUser(res.user))
      .catch((err: unknown) => {
        if (err instanceof ApiError && err.status === 401) {
          navigate('/admin/login', { replace: true });
        } else {
          setFailed(true);
        }
      });
  }, [navigate]);

  async function logout() {
    try {
      await api.post('/admin/logout', {});
    } finally {
      navigate('/admin/login', { replace: true });
    }
  }

  if (failed) {
    return (
      <div className="page">
        <div className="card error-card">No se pudo cargar la sesión. Recarga la página.</div>
      </div>
    );
  }

  if (!user) {
    return (
      <div className="page">
        <p className="muted">Cargando…</p>
      </div>
    );
  }

  return (
    <div className="admin">
      <header className="topbar">
        <Brand />
        <nav className="nav">
          <NavLink to="/admin/reservas">Reservas</NavLink>
          <NavLink to="/admin/tipos">Tipos de evento</NavLink>
          <NavLink to="/admin/disponibilidad">Disponibilidad</NavLink>
          <NavLink to="/admin/integraciones">Integraciones</NavLink>
        </nav>
        <div className="topbar-user">
          <span>{user.name}</span>
          <button type="button" className="btn ghost small" onClick={logout}>
            Salir
          </button>
        </div>
      </header>
      <main className="admin-main">
        <Outlet />
      </main>
    </div>
  );
}
