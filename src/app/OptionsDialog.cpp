#include "app/OptionsDialog.h"
#include "core/I18n.h"
#include "app/Zoom.h"
#include "app/Alerts.h"
#include "app/Background.h"
#include "app/Backup.h"
#include "core/Settings.h"
#include "ui/Kit.h"
#include "ui/Theme.h"
#include "ui/Touch.h"
#include <QPainter>
#include <QPainterPath>
#include <QMouseEvent>
#include <QKeyEvent>
#include <QCoreApplication>
#include <QScrollArea>
#include <QMainWindow>
#include <QScrollBar>
#include <QDesktopServices>
#include <QDir>
#include <QUrl>
#include <cmath>

namespace options {
namespace {
QString otr(const char* s) { return QCoreApplication::translate("options", s); }
}

// The dialog's content, painted: title row, language, themes, footer. Lays itself out for its width (narrow: a phone).
class Body : public QWidget {
public:
  explicit Body(QWidget* parent) : QWidget(parent) {
    setMouseTracking(true);
    // 2.5.0, as Deepwater Mark 4 0.4.4: the daily copy's state (copying, last copy, error) is shown in its section
    connect(&app::Backup::instance(), &app::Backup::changed, this, [this] {
      if (auto* d = qobject_cast<OptionsDialog*>(window())) d->fit();
      update();
    });
  }
  int heightFor(int w) const { return layout(w).height; }
protected:
  void paintEvent(QPaintEvent*) override;
  void mouseMoveEvent(QMouseEvent*) override;
  void mousePressEvent(QMouseEvent*) override;
  void mouseReleaseEvent(QMouseEvent*) override { m_dragging = false; }
  void leaveEvent(QEvent*) override { if (m_hover != None) { m_hover = None; update(); } }
private:
  enum Hit { None, Close, LangEn, LangFr, Restart, DataToggle = 44, AlertResults, AlertProblems, AlertSound, AlertTry, BackupNow,
             BackupOpen, ZoomFirst = 60, ThemeFirst = 100 };
  struct Area { QRectF r; int id; };
  struct Layout {
    bool narrow = false;
    qreal pad = 26;
    QRectF close, langHint, themeHint, footer;
    qreal langLabelY = 0, themeLabelY = 0, zoomLabelY = 0, dataLabelY = 0, alertLabelY = 0, backupLabelY = 0;
    QRectF zoomHint, dataHint, alertHint, backupHint;
    QList<Area> areas;
    int height = 0;
  };
  Layout layout(int w) const;
  int hitAt(const QPointF& p) const {
    for (const auto& a : layout(width()).areas) if (a.r.contains(p)) return a.id;
    return None;
  }
  int m_hover = None;
  QPointF m_dragFrom; bool m_dragging = false;
  // 2.5.0, as Deepwater Mark 4 0.4.2: the data kept fresh while its page is not shown (app/Background)
  static QString dataHintText() {
    return otr("Quotes every minute, news and calendar at each source's own pace, even when their page is not shown. A little more battery and network.");
  }
  // 2.5.0, as Deepwater Mark 4 0.4.4: alerts (app/Alerts) and the daily copy (app/Backup)
  static QString alertHintText() {
    return otr("A Windows notification when a figure is published or when something is wrong with the data. Never on prices.");
  }
  static QString backupHintText() {
    auto& b = app::Backup::instance();
    if (b.running()) return otr("Copying…");
    if (!b.error().isEmpty()) return b.error();
    const QDateTime l = app::Backup::last();
    return otr("Settings, journal and records, copied once a day on this computer; the last 14 days are kept.") + " " +
           (l.isValid() ? otr("Last copy: %1.").arg(i18n::locale().toString(l, "d MMM HH:mm")) : otr("No copy yet."));
  }
  static QString zoomHintText() {
    QString t = zoom::saved() == zoom::active()
                    ? otr("Size of the whole interface. A new zoom applies when Deepwater restarts (Cmd+= / Cmd+- / Cmd+0).")
                    : otr("Size of the whole interface. %1 % is chosen: it applies when Deepwater restarts.").arg(zoom::saved());
#ifndef Q_OS_DARWIN
    t.replace(QLatin1String("Cmd+"), QLatin1String("Ctrl+"));   // 2.5.0: the keys of this keyboard (Qt's Cmd is Ctrl here)
#endif
    return t;
  }
};

Body::Layout Body::layout(int w) const {
  Layout L;
  L.narrow = w < 560;
  L.pad = L.narrow ? 16 : 26;
  const qreal pad = L.pad, inner = w - 2 * pad;
  L.close = L.narrow ? QRectF(w - 46, 11, 36, 36) : QRectF(w - 44, 16, 26, 26);
  L.areas << Area{L.close, Close};
  const QFontMetricsF fh(theme::sans(12));
  auto hintH = [&](const QString& s) { return std::ceil(fh.boundingRect(QRectF(0, 0, inner, 200), Qt::TextWordWrap, s).height()); };
  // language
  qreal y = 92;
  L.langLabelY = y;
  const qreal lh = std::max<qreal>(22, hintH(otr("Interface language. Numbers keep the 1,234.56 format.")));
  L.langHint = QRectF(pad, y + 6, inner, lh);
  y = L.langHint.bottom() + 6;
  const qreal half = (inner - 10) / 2.0;
  L.areas << Area{QRectF(pad, y, half, 46), LangEn} << Area{QRectF(pad + half + 10, y, half, 46), LangFr};
  y += 46 + 38;
  // zoom: five levels on one row; RESTART NOW under them while the chosen level waits for a restart
  L.zoomLabelY = y;
  const qreal zh = std::max<qreal>(22, hintH(zoomHintText()));
  L.zoomHint = QRectF(pad, y + 6, inner, zh);
  y = L.zoomHint.bottom() + 6;
  const int nz = int(zoom::levels().size());
  const qreal zw = (inner - 8 * (nz - 1)) / nz;
  for (int i = 0; i < nz; ++i) L.areas << Area{QRectF(pad + i * (zw + 8), y, zw, 40), ZoomFirst + i};
  y += 40;
#ifndef Q_OS_IOS
  if (zoom::saved() != zoom::active()) { L.areas << Area{QRectF(pad, y + 10, std::min<qreal>(inner, 240), 34), Restart}; y += 44; }
#endif
  y += 38;
  // theme
  L.themeLabelY = y;
  const qreal th = std::max<qreal>(22, hintH(otr("Colours of the whole application. Hover a theme for its description.")));
  L.themeHint = QRectF(pad, y + 6, inner, th);
  y = L.themeHint.bottom() + 6;
  const qreal ch = L.narrow ? 58 : 54;
  const auto& themes = theme::themes();
  for (int i = 0; i < themes.size(); ++i)
    L.areas << Area{QRectF(pad + (i % 2) * (half + 10), y + (i / 2) * (ch + 8), half, ch), ThemeFirst + i};
  y += ((themes.size() + 1) / 2) * (ch + 8) - 8;
  // data: one switch (keep the data fresh while its page is not shown)
  y += 38;
  L.dataLabelY = y;
  const qreal dh = std::max<qreal>(22, hintH(dataHintText()));
  L.dataHint = QRectF(pad, y + 6, inner, dh);
  y = L.dataHint.bottom() + 6;
  L.areas << Area{QRectF(pad, y, inner, 46), DataToggle};
  y += 46;
#ifdef Q_OS_WIN
  // alerts: two kinds, the sound, and a button to try one
  y += 38;
  L.alertLabelY = y;
  L.alertHint = QRectF(pad, y + 6, inner, std::max<qreal>(22, hintH(alertHintText())));
  y = L.alertHint.bottom() + 6;
  for (int id : {int(AlertResults), int(AlertProblems)}) { L.areas << Area{QRectF(pad, y, inner, 46), id}; y += 46 + 8; }
  L.areas << Area{QRectF(pad, y, half, 46), AlertSound} << Area{QRectF(pad + half + 10, y, half, 46), AlertTry};
  y += 46;
#endif
#ifndef Q_OS_IOS
  // the daily copy
  y += 38;
  L.backupLabelY = y;
  L.backupHint = QRectF(pad, y + 6, inner, std::max<qreal>(22, hintH(backupHintText())));
  y = L.backupHint.bottom() + 6;
  L.areas << Area{QRectF(pad, y, half, 46), BackupNow} << Area{QRectF(pad + half + 10, y, half, 46), BackupOpen};
  y += 46;
#endif
  // footer
  const QFontMetricsF ff(theme::mono(10, QFont::Normal, 1.0));
  const qreal fh2 = std::ceil(ff.boundingRect(QRectF(0, 0, inner, 200), Qt::TextWordWrap, otr("Changes apply immediately and are saved.  Esc closes.")).height());
  L.footer = QRectF(pad, y + 14, inner, std::max<qreal>(32, fh2));
  L.height = int(L.footer.bottom() + 14);
  return L;
}

void Body::paintEvent(QPaintEvent*) {
  QPainter p(this);
  p.setRenderHint(QPainter::Antialiasing);
  const auto& c = theme::pal();
  const Layout L = layout(width());
  const qreal pad = L.pad;

  // title row
  p.setPen(Qt::NoPen); p.setBrush(c.accent); p.drawEllipse(QPointF(pad + 3, 31), 3, 3);
  p.setFont(theme::mono(13, QFont::Bold, 3.0)); p.setPen(c.accentText);
  p.drawText(QPointF(pad + 14, 36), otr("OPTIONS"));
  const QRectF xr = L.close;
  p.setPen(QPen(m_hover == Close ? c.text : c.textDim, 1.6, Qt::SolidLine, Qt::RoundCap));
  p.drawLine(xr.center() + QPointF(-6, -6), xr.center() + QPointF(6, 6));
  p.drawLine(xr.center() + QPointF(6, -6), xr.center() + QPointF(-6, 6));
  p.fillRect(QRectF(pad, 58, width() - 2 * pad, 1), c.divider);

  auto section = [&](qreal y, const QString& label, const QRectF& hintRect, const QString& hint) {
    p.setFont(theme::microLabel()); p.setPen(c.textMute);
    p.drawText(QPointF(pad, y), label);
    p.setFont(theme::sans(12)); p.setPen(c.textDim);
    p.drawText(hintRect, Qt::AlignLeft | Qt::AlignVCenter | Qt::TextWordWrap, hint);
  };

  // language
  section(L.langLabelY, otr("LANGUAGE"), L.langHint, otr("Interface language. Numbers keep the 1,234.56 format."));
  const bool fr = i18n::current() == i18n::Lang::French;
  for (const auto& a : L.areas) {
    if (a.id != LangEn && a.id != LangFr) continue;
    const bool on = (a.id == LangFr) == fr, hov = a.id == m_hover;
    p.setPen(QPen(on ? c.accent : hov ? c.borderHi : c.border, 1));
    p.setBrush(on ? c.accentDim : hov ? c.panelAlt : theme::map("#0e0a05"));
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    const qreal in = L.narrow ? 12 : 16;
    p.setFont(theme::mono(13, QFont::Bold, L.narrow ? 1.0 : 1.5)); p.setPen(on ? c.accent : hov ? c.text : c.textDim);
    p.drawText(a.r.adjusted(in, 0, 0, 0), Qt::AlignVCenter | Qt::AlignLeft, a.id == LangEn ? "ENGLISH" : "FRANÇAIS");
    p.setFont(theme::mono(10, QFont::Medium, 1.5)); p.setPen(on ? theme::alpha(c.accent, 170) : c.textMute);
    p.drawText(a.r.adjusted(0, 0, -in, 0), Qt::AlignVCenter | Qt::AlignRight, a.id == LangEn ? "EN" : "FR");
  }

  // zoom
  section(L.zoomLabelY, otr("ZOOM"), L.zoomHint, zoomHintText());
  for (const auto& a : L.areas) {
    if (a.id == Restart) {
      const bool hov = a.id == m_hover;
      p.setPen(QPen(c.accent, 1)); p.setBrush(hov ? c.accent : c.accentDim);
      p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
      p.setFont(theme::mono(11, QFont::Bold, 1.5)); p.setPen(hov ? theme::onAccent() : c.accent);
      p.drawText(a.r, Qt::AlignCenter, otr("RESTART NOW"));
      continue;
    }
    if (a.id < ZoomFirst || a.id >= ThemeFirst) continue;
    const int lvl = zoom::levels()[a.id - ZoomFirst];
    const bool on = lvl == zoom::saved(), hov = a.id == m_hover;
    p.setPen(QPen(on ? c.accent : hov ? c.borderHi : c.border, 1));
    p.setBrush(on ? c.accentDim : hov ? c.panelAlt : theme::map("#0e0a05"));
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    p.setFont(theme::mono(12, QFont::Bold, 1.0)); p.setPen(on ? c.accent : hov ? c.text : c.textDim);
    p.drawText(a.r, Qt::AlignCenter, QString("%1 %").arg(lvl));
  }

  // theme
  section(L.themeLabelY, otr("THEME"), L.themeHint, otr("Colours of the whole application. Hover a theme for its description."));
  const auto& th = theme::themes();
  const QString cur = theme::currentId();
  for (const auto& a : L.areas) {
    if (a.id < ThemeFirst) continue;
    const auto& info = th[a.id - ThemeFirst];
    const auto& r = info.roles;
    const bool on = info.id == cur, hov = a.id == m_hover;
    // each card is drawn in its own theme's colours: a small preview
    p.setPen(QPen(on ? c.accent : hov ? c.borderHi : c.border, on ? 2 : 1));
    p.setBrush(r.background);
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    const QColor sw[] = {r.panel, r.accent, r.up, r.down, r.text};
    const QString name = QCoreApplication::translate("theme", info.name).toUpper();
    const QString kind = info.id == "deepwater" ? otr("DEFAULT") : info.dark ? otr("DARK") : otr("LIGHT");
    if (L.narrow) {
      // a phone: the name on its own row, the swatches and the kind under it
      p.setFont(theme::mono(12, QFont::Bold, 1.0)); p.setPen(r.accent);
      p.drawText(QRectF(a.r.left() + 10, a.r.top() + 8, a.r.width() - 34, 20), Qt::AlignLeft | Qt::AlignVCenter,
                 QFontMetricsF(p.font()).elidedText(name, Qt::ElideRight, a.r.width() - 34));
      qreal x = a.r.left() + 10;
      for (const QColor& col : sw) {
        p.setPen(QPen(r.panelLine, 1)); p.setBrush(col);
        p.drawRoundedRect(QRectF(x, a.r.top() + 34, 10, 10), 2, 2);
        x += 13;
      }
      p.setFont(theme::mono(9, QFont::Medium, 1.0)); p.setPen(r.textDim);
      p.drawText(QRectF(x + 4, a.r.top() + 30, a.r.right() - 8 - x - 4, 18), Qt::AlignRight | Qt::AlignVCenter, kind);
    } else {
      qreal x = a.r.left() + 12;
      for (const QColor& col : sw) {
        p.setPen(QPen(r.panelLine, 1)); p.setBrush(col);
        p.drawRoundedRect(QRectF(x, a.r.top() + 12, 12, 12), 2, 2);
        x += 15;
      }
      p.setFont(theme::mono(12, QFont::Bold, 1.5)); p.setPen(r.accent);
      p.drawText(QPointF(x + 8, a.r.top() + 23), name);
      p.setFont(theme::mono(9, QFont::Medium, 1.2)); p.setPen(r.textDim);
      p.drawText(QRectF(a.r.left() + 12, a.r.top() + 30, a.r.width() - 24, 18), Qt::AlignLeft | Qt::AlignVCenter, kind);
    }
    if (on) {   // check mark
      p.setPen(QPen(r.accent, 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin)); p.setBrush(Qt::NoBrush);
      const QPointF o(a.r.right() - (L.narrow ? 14 : 20), L.narrow ? a.r.top() + 18 : a.r.center().y());
      p.drawPolyline(QPolygonF{o + QPointF(-6, 0), o + QPointF(-2, 4), o + QPointF(6, -5)});
    }
  }

  // data: a switch, ON / OFF at the right
  section(L.dataLabelY, otr("DATA"), L.dataHint, dataHintText());
  for (const auto& a : L.areas) {
    if (a.id != DataToggle) continue;
    const bool on = app::Background::enabled(), hov = a.id == m_hover;
    p.setPen(QPen(on ? c.accent : hov ? c.borderHi : c.border, 1));
    p.setBrush(on ? c.accentDim : hov ? c.panelAlt : theme::map("#0e0a05"));
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    const qreal in = L.narrow ? 12 : 16;
    const QString text = otr("Keep data fresh when its page is not shown");
    p.setFont(theme::mono(L.narrow ? 11 : 12, QFont::Bold, 1.0)); p.setPen(on ? c.accent : hov ? c.text : c.textDim);
    p.drawText(a.r.adjusted(in, 0, -(in + 44), 0), Qt::AlignVCenter | Qt::AlignLeft,
               QFontMetricsF(p.font()).elidedText(text, Qt::ElideRight, a.r.width() - 2 * in - 44));
    p.setFont(theme::mono(10, QFont::Medium, 1.5)); p.setPen(on ? theme::alpha(c.accent, 200) : c.textMute);
    p.drawText(a.r.adjusted(0, 0, -in, 0), Qt::AlignVCenter | Qt::AlignRight, on ? otr("ON") : otr("OFF"));
  }

  // alerts and backup: switches drawn as the data's, and buttons
  auto toggle = [&](const Area& a, const QString& text, bool on) {
    const bool hov = a.id == m_hover;
    p.setPen(QPen(on ? c.accent : hov ? c.borderHi : c.border, 1));
    p.setBrush(on ? c.accentDim : hov ? c.panelAlt : theme::map("#0e0a05"));
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    const qreal in = L.narrow ? 12 : 16;
    p.setFont(theme::mono(L.narrow ? 11 : 12, QFont::Bold, 1.0)); p.setPen(on ? c.accent : hov ? c.text : c.textDim);
    p.drawText(a.r.adjusted(in, 0, -(in + 44), 0), Qt::AlignVCenter | Qt::AlignLeft,
               QFontMetricsF(p.font()).elidedText(text, Qt::ElideRight, a.r.width() - 2 * in - 44));
    p.setFont(theme::mono(10, QFont::Medium, 1.5)); p.setPen(on ? theme::alpha(c.accent, 200) : c.textMute);
    p.drawText(a.r.adjusted(0, 0, -in, 0), Qt::AlignVCenter | Qt::AlignRight, on ? otr("ON") : otr("OFF"));
  };
  auto button = [&](const Area& a, const QString& text) {
    const bool hov = a.id == m_hover;
    p.setPen(QPen(hov ? c.borderHi : c.border, 1));
    p.setBrush(hov ? c.panelAlt : theme::map("#0e0a05"));
    p.drawRoundedRect(a.r.adjusted(.5, .5, -.5, -.5), 3, 3);
    p.setFont(theme::mono(L.narrow ? 10 : 11, QFont::Bold, 1.0)); p.setPen(hov ? c.text : c.textDim);
    p.drawText(a.r.adjusted(8, 0, -8, 0), Qt::AlignCenter, QFontMetricsF(p.font()).elidedText(text, Qt::ElideRight, a.r.width() - 16));
  };
  if (L.alertLabelY > 0) section(L.alertLabelY, otr("ALERTS"), L.alertHint, alertHintText());
  if (L.backupLabelY > 0) section(L.backupLabelY, otr("BACKUP"), L.backupHint, backupHintText());
  for (const auto& a : L.areas) {
    if (a.id == AlertResults) toggle(a, otr("Results of high-impact releases"), app::Alerts::on(app::Alerts::Results));
    else if (a.id == AlertProblems) toggle(a, otr("Problems found by the data check"), app::Alerts::on(app::Alerts::Problems));
    else if (a.id == AlertSound) toggle(a, otr("Sound"), app::Alerts::on(app::Alerts::Sound));
    else if (a.id == AlertTry) button(a, otr("TRY ONE"));
    else if (a.id == BackupNow) button(a, otr("COPY NOW"));
    else if (a.id == BackupOpen) button(a, otr("OPEN THE FOLDER"));
  }

  // footer
  p.setFont(theme::mono(10, QFont::Normal, 1.0)); p.setPen(c.textFaint);
  p.drawText(L.footer, Qt::AlignLeft | Qt::AlignVCenter | Qt::TextWordWrap, otr("Changes apply immediately and are saved.  Esc closes."));
}

void Body::mouseMoveEvent(QMouseEvent* e) {
  if (m_dragging) { window()->move(window()->pos() + (e->globalPosition() - m_dragFrom).toPoint()); m_dragFrom = e->globalPosition(); return; }
  const int h = hitAt(e->position());
  if (h != m_hover) {
    m_hover = h; setCursor(h == None ? Qt::ArrowCursor : Qt::PointingHandCursor); update();
    setToolTip(h >= ThemeFirst ? QCoreApplication::translate("theme", theme::themes()[h - ThemeFirst].description) : QString());
  }
}
void Body::mousePressEvent(QMouseEvent* e) {
  const int h = hitAt(e->position());
  // drag the window by its title row (not on a phone: it fills the width there)
  if (h == None && e->position().y() < 58 && !ui::touch::enabled()) { m_dragging = true; m_dragFrom = e->globalPosition(); return; }
  if (h == Close) { if (auto* d = qobject_cast<QDialog*>(window())) d->accept(); return; }
  if (h == LangEn) i18n::setLanguage(i18n::Lang::English);
  else if (h == LangFr) i18n::setLanguage(i18n::Lang::French);
  else if (h == Restart) zoom::restart();
  else if (h == DataToggle) app::Background::setEnabled(!app::Background::enabled());
  else if (h == AlertResults) app::Alerts::setOn(app::Alerts::Results, !app::Alerts::on(app::Alerts::Results));
  else if (h == AlertProblems) app::Alerts::setOn(app::Alerts::Problems, !app::Alerts::on(app::Alerts::Problems));
  else if (h == AlertSound) app::Alerts::setOn(app::Alerts::Sound, !app::Alerts::on(app::Alerts::Sound));
  else if (h == AlertTry) app::Alerts::instance().tryOne();
  else if (h == BackupNow) app::Backup::instance().runNow();
  else if (h == BackupOpen) { QDir().mkpath(app::Backup::folder()); QDesktopServices::openUrl(QUrl::fromLocalFile(app::Backup::folder())); }
  else if (h >= ZoomFirst && h < ThemeFirst) {
    // the choice is saved here; the button under the row restarts (no question while the dialog is open)
    settings::setValue("ui.zoom", zoom::levels()[h - ZoomFirst]);
    if (auto* d = qobject_cast<OptionsDialog*>(window())) d->fit();
  }
  else if (h >= ThemeFirst) theme::setCurrent(theme::themes()[h - ThemeFirst].id);
  update();
}
}  // namespace options

OptionsDialog::OptionsDialog(QWidget* parent) : QDialog(parent) {
  setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
  setAttribute(Qt::WA_TranslucentBackground);
  setModal(true);
  m_scroll = new QScrollArea(this);
  m_scroll->setFrameShape(QFrame::NoFrame);
  m_scroll->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
  m_scroll->setStyleSheet("QScrollArea { background: transparent; }");
  m_scroll->viewport()->setAutoFillBackground(false);
  m_body = new options::Body(m_scroll);
  m_scroll->setWidget(m_body);
  m_body->setAutoFillBackground(false);   // setWidget turns it on: the content is painted on the dialog's own fill
  fit();
  // the dialog itself follows a language change at once (a hint may wrap differently)
  connect(&i18n::Notifier::instance(), &i18n::Notifier::changed, this, [this] { fit(); m_body->update(); });
  connect(&theme::Notifier::instance(), &theme::Notifier::changed, this, [this] { update(); m_body->update(); });
}

void OptionsDialog::fit() {
  // the main window's content (its central widget: clear of a phone's status bar and home bar), in screen coordinates
  const QWidget* host = parentWidget() ? parentWidget()->window() : nullptr;
  QRect area = host ? host->geometry() : QRect(0, 0, 640, 612);
  if (auto* mw = qobject_cast<const QMainWindow*>(host); mw && mw->centralWidget())
    area = QRect(mw->centralWidget()->mapToGlobal(QPoint(0, 0)), mw->centralWidget()->size());
  const QSize avail = area.size();
  const int w = std::min(640, avail.width() - (ui::compact(avail.width()) ? 16 : 48));
  const int content = m_body->heightFor(w);
  const int h = std::min(content, avail.height() - 16);
  setFixedSize(w, h);
  m_body->setFixedSize(w - (content > h ? 6 : 0), content);   // 6: the scroll bar, when the content scrolls
  if (host) move(area.center() - QPoint(w / 2, h / 2));
}

void OptionsDialog::resizeEvent(QResizeEvent*) { m_scroll->setGeometry(rect()); }

void OptionsDialog::paintEvent(QPaintEvent*) {
  QPainter p(this);
  p.setRenderHint(QPainter::Antialiasing);
  const auto& c = theme::pal();
  p.setPen(QPen(c.borderHi, 1)); p.setBrush(theme::map("#0b0804"));
  p.drawRoundedRect(QRectF(rect()).adjusted(0.5, 0.5, -0.5, -0.5), 4, 4);
  ui::drawBrackets(p, QRectF(rect()).adjusted(4, 4, -4, -4), c.accent, 12);
}

void OptionsDialog::keyPressEvent(QKeyEvent* e) {
  if (e->key() == Qt::Key_Escape) { accept(); return; }
  QDialog::keyPressEvent(e);
}
