import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { BookPage } from './pages/BookPage';
import { ManageBookingPage } from './pages/ManageBookingPage';
import { AdminLayout } from './pages/admin/AdminLayout';
import { AvailabilityPage } from './pages/admin/AvailabilityPage';
import { BookingsPage } from './pages/admin/BookingsPage';
import { EventTypesPage } from './pages/admin/EventTypesPage';
import { IntegrationsPage } from './pages/admin/IntegrationsPage';
import { LoginPage } from './pages/admin/LoginPage';

export default function App() {
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Navigate to="/admin/reservas" replace />} />
        <Route path="/book/:slug" element={<BookPage />} />
        <Route path="/booking/manage/:token" element={<ManageBookingPage />} />
        <Route path="/admin/login" element={<LoginPage />} />
        <Route path="/admin" element={<AdminLayout />}>
          <Route index element={<Navigate to="/admin/reservas" replace />} />
          <Route path="reservas" element={<BookingsPage />} />
          <Route path="tipos" element={<EventTypesPage />} />
          <Route path="disponibilidad" element={<AvailabilityPage />} />
          <Route path="integraciones" element={<IntegrationsPage />} />
        </Route>
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </BrowserRouter>
  );
}
