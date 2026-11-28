#include "app/Backup.h"
#include "core/Paths.h"
#include "core/Process.h"
#include "core/Settings.h"
#include <QCoreApplication>
#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSettings>
#include <QSqlDatabase>
#include <QSqlQuery>
#include <QThread>
#include <QtConcurrent>

namespace app {
namespace {
QString tx(const char* s) { return QCoreApplication::translate("backup", s); }
// folders of the data that are not copied
const QStringList kLeftOut{QStringLiteral("cache"), QStringLiteral("technical-data"), QStringLiteral("macro-data"), QStringLiteral("mcp")};
// 2.5.0 (2026-11-28): the models (hundreds of MB) are not copied into every day: fourteen copies of them filled the disk.
// One copy beside the days, in <folder>/modeles, written again only for a model that changed.
const QString kModels = QStringLiteral("models"), kModelsCopy = QStringLiteral("modeles");

// A model in that copy: left as it is when it has the source's size and time; otherwise copied again, beside it, then
// put in its place (a copy cut short never replaces the good one), with the source's time.
bool keepModel(const QString& src, const QString& dst) {
  const QFileInfo s(src), d(dst);
  if (d.exists() && d.size() == s.size() && qAbs(d.lastModified().msecsTo(s.lastModified())) < 2000) return true;
  QDir().mkpath(d.absolutePath());
  const QString part = dst + ".partiel";
  QFile::remove(part);
  if (!QFile::copy(src, part)) return false;
  {
    QFile f(part);
    if (f.open(QIODevice::ReadWrite)) f.setFileTime(s.lastModified(), QFileDevice::FileModificationTime);
  }
  QFile::remove(dst);
  return QFile::rename(part, dst);
}

QStringList filesOf(const QString& dir) {
  QStringList out;
  QDirIterator it(dir, QDir::Files | QDir::Hidden | QDir::NoSymLinks, QDirIterator::Subdirectories);
  while (it.hasNext()) {
    const QString rel = QDir(dir).relativeFilePath(it.next());
    if (!kLeftOut.contains(rel.section('/', 0, 0)) && !rel.endsWith(".lock")) out << rel;
  }
  out.sort();
  return out;
}

// 2.5.0: a SQLite database (the trials' record) copied by SQLite itself, whole and consistent while Deepwater writes to
// it: copied file by file, the database and its WAL journal could be caught at two different moments.
bool copyDatabase(const QString& src, const QString& dst) {
  const QString name = QStringLiteral("backup-%1").arg(quintptr(QThread::currentThreadId()));
  bool ok = false;
  {
    QSqlDatabase db = QSqlDatabase::addDatabase(QStringLiteral("QSQLITE"), name);
    db.setDatabaseName(src);
    db.setConnectOptions(QStringLiteral("QSQLITE_BUSY_TIMEOUT=10000"));
    if (db.open()) {
      QSqlQuery q(db);
      q.prepare(QStringLiteral("VACUUM INTO ?"));
      q.addBindValue(dst);
      ok = q.exec();
    }
    db.close();
  }
  QSqlDatabase::removeDatabase(name);
  if (ok) return true;
  QFile::remove(dst);   // as before: the file and its journal as they are
  if (!QFile::copy(src, dst)) return false;
  for (const char* s : {"-wal", "-shm"})
    if (QFileInfo::exists(src + s)) QFile::copy(src + s, dst + s);
  return true;
}

// The Myfxbook email and session never go into a copy of the settings (Deepwater Mark II, 2.5.0).
const char* const kMyfxbookKeys[] = {"positioning/myfxbookEmail", "positioning/myfxbookSession"};
// A copy Qt reads itself (the trial's INI; the plist on macOS, the INI on Linux): its keys removed.
bool dropMyfxbookKeys(const QString& file, QSettings::Format format) {
  QSettings c(file, format);
  for (const char* k : kMyfxbookKeys) c.remove(QLatin1String(k));
  c.sync();
  return c.status() == QSettings::NoError;
}
#ifdef Q_OS_WIN
// Windows' export of the key (reg.exe: UTF-16 text with its mark): the lines that name them.
bool dropMyfxbookLines(const QString& file) {
  QFile f(file);
  if (!f.open(QIODevice::ReadOnly)) return false;
  const QByteArray raw = f.readAll();
  f.close();
  static const QByteArray kMark("\xFF\xFE", 2);   // UTF-16 LE, as reg.exe writes it
  const bool wide = raw.startsWith(kMark);
  const QString text = wide ? QString::fromUtf16(reinterpret_cast<const char16_t*>(raw.constData() + 2), (raw.size() - 2) / 2)
                            : QString::fromUtf8(raw);
  static const QRegularExpression secretLine(QStringLiteral("^\"?myfxbook(Email|Session)\"?\\s*="), QRegularExpression::CaseInsensitiveOption);
  QStringList kept;
  for (const QString& line : text.split(QLatin1Char('\n')))
    if (!secretLine.match(line.trimmed()).hasMatch()) kept << line;
  const QString out = kept.join(QLatin1Char('\n'));
  QByteArray bytes;
  if (wide) { bytes = kMark; bytes.append(reinterpret_cast<const char*>(out.utf16()), out.size() * 2); }
  else bytes = out.toUtf8();
  if (!f.open(QIODevice::WriteOnly | QIODevice::Truncate)) return false;
  return f.write(bytes) == bytes.size();
}
#endif

// The settings: the profile's file in a trial, the registry's key exported by Windows itself otherwise; without Myfxbook.
bool saveSettings(const QString& to) {
  if (settings::isTestProfile())
    return QFile::copy(qEnvironmentVariable("DW_PROFILE") + "/settings.ini", to + "/reglages.ini") &&
           dropMyfxbookKeys(to + "/reglages.ini", QSettings::IniFormat);
#ifdef Q_OS_WIN
  QString k = QSettings().fileName();                     // \\HKEY_CURRENT_USER\\Software\\…
  while (k.startsWith('\\') || k.startsWith('/')) k.remove(0, 1);
  dw::Process p;
  p.start(QStringLiteral("reg.exe"), {QStringLiteral("export"), k, QDir::toNativeSeparators(to + "/reglages.reg"), QStringLiteral("/y")});
  return p.waitForFinished(20000) && p.exitCode() == 0 && QFileInfo(to + "/reglages.reg").size() > 0 && dropMyfxbookLines(to + "/reglages.reg");
#else
  QSettings s;
  s.sync();
  const QString copy = to + "/" + QFileInfo(s.fileName()).fileName();
  return !QFileInfo::exists(s.fileName()) || (QFile::copy(s.fileName(), copy) && dropMyfxbookKeys(copy, QSettings::NativeFormat));
#endif
}
}

Backup& Backup::instance() { static Backup* b = new Backup; return *b; }
Backup::Backup() { connect(&m_timer, &QTimer::timeout, this, &Backup::look); }

QString Backup::folder() {
  return settings::isTestProfile() ? qEnvironmentVariable("DW_PROFILE") + "/sauvegardes" : QDir::homePath() + "/DEEPWATER MARK II - Saves";   // 2.5.0: apart from Deepwater Mark 4's copies
}

QDateTime Backup::last() {
  static const QRegularExpression rx(QStringLiteral("^\\d{4}-\\d{2}-\\d{2}$"));
  QDateTime t;
  for (const QFileInfo& d : QDir(folder()).entryInfoList(QDir::Dirs | QDir::NoDotAndDotDot))
    if (rx.match(d.fileName()).hasMatch()) {
      const QDateTime at = QFileInfo(d.filePath() + "/LISEZ-MOI.txt").lastModified();
      if (at.isValid() && at > t) t = at;
    }
  return t;
}

void Backup::start() {
  // 2.5.0 (2026-11-28): not on iOS, where Options shows no BACKUP section: a daily copy of the whole data folder, 14 days
  // kept, would fill the phone's storage without the user ever seeing it.
#ifndef Q_OS_IOS
  if (m_started) return;
  m_started = true;
  m_timer.start(60 * 60 * 1000);
  QTimer::singleShot(120 * 1000, this, &Backup::look);
#endif
}

void Backup::look() {
  const QDateTime l = last();
  if (!l.isValid() || l.date() != QDate::currentDate()) runNow();
}

void Backup::runNow() {
  if (m_running) return;
  m_running = true;
  m_error.clear();
  emit changed();
  QtConcurrent::run(&Backup::run, paths::data(), folder(), QDate::currentDate(), 14).then(this, [this](const QString& err) {
    m_running = false;
    m_error = err;
    emit changed();
  });
}

QString Backup::run(const QString& dataDir, const QString& folder, const QDate& day, int keep) {
  const QString name = day.toString(Qt::ISODate), part = folder + "/" + name + ".partiel", to = folder + "/" + name;
  QDir(part).removeRecursively();
  if (!QDir().mkpath(part + "/donnees")) return tx("The folder %1 cannot be written.").arg(QDir::toNativeSeparators(folder));
  if (!saveSettings(part)) { QDir(part).removeRecursively(); return tx("The settings could not be copied."); }
  int n = 0, models = 0;
  qint64 bytes = 0;
  const QStringList files = filesOf(dataDir);
  static const QRegularExpression journal(QStringLiteral("-(wal|shm|journal)$"));
  for (const QString& rel : files) {
    if (rel.contains(journal) && files.contains(QString(rel).remove(journal))) continue;   // in its database's copy
    if (rel.section('/', 0, 0) == kModels) {   // the shared copy of the models, not today's folder
      const QString src = dataDir + "/" + rel;
      if (!keepModel(src, folder + "/" + kModelsCopy + "/" + rel.section('/', 1))) {
        if (!QFileInfo::exists(src)) continue;             // removed meanwhile
        QDir(part).removeRecursively();
        return tx("%1 could not be copied.").arg(rel);
      }
      ++models;
      continue;
    }
    const QString src = dataDir + "/" + rel, dst = part + "/donnees/" + rel;
    QDir().mkpath(QFileInfo(dst).absolutePath());
    if (!(rel.endsWith(QLatin1String(".sqlite")) ? copyDatabase(src, dst) : QFile::copy(src, dst))) {
      if (!QFileInfo::exists(src)) continue;               // removed meanwhile
      QDir(part).removeRecursively();
      return tx("%1 could not be copied.").arg(rel);
    }
    ++n;
    bytes += QFileInfo(dst).size();
  }
  QFile r(part + "/LISEZ-MOI.txt");
  if (!r.open(QIODevice::WriteOnly)) { QDir(part).removeRecursively(); return tx("The folder %1 cannot be written.").arg(QDir::toNativeSeparators(folder)); }
  // one sentence a line (the translation files hold no line breaks)
#if defined(Q_OS_MACOS)
  // 2.5.0 (2026-11-28): on macOS the settings are a .plist, not reglages.reg; macOS caches them, so they go back with
  // `defaults import` (its domain is the file's name without .plist), not by copying the file
  const QFileInfo plist(QSettings().fileName());
  const QString restore = tx("To put them back: 1. quit Deepwater; 2. in Terminal, type: defaults import %1 followed by the path of %2 in this folder (the settings); 3. copy what is in the folder donnees into %3.")
                              .arg(plist.completeBaseName(), plist.fileName(), dataDir);
#else
  const QString restore = tx("To put them back: 1. quit Deepwater; 2. double-click reglages.reg (the settings); 3. copy what is in the folder donnees into %1.").arg(QDir::toNativeSeparators(dataDir));
#endif
  QStringList lines{
      tx("Deepwater's settings and records on %1: %2 files, %3 KB.").arg(name).arg(n).arg(bytes / 1024),
      restore,
      tx("Your Myfxbook sign-in is not in the copy: sign in again after putting it back.")};
  if (models > 0)
    lines << tx("The models are in the folder modeles, beside the days, copied again only when they change. To put them back, copy what is in it into %1.")
                 .arg(QDir::toNativeSeparators(dataDir + "/" + kModels));
  r.write((lines.join("\r\n") + "\r\n").toUtf8());
  r.close();
  QDir(to).removeRecursively();                            // today's earlier copy
  if (!QDir().rename(part, to)) return tx("The folder %1 cannot be written.").arg(QDir::toNativeSeparators(folder));
  // the copies too old: only folders this class named
  static const QRegularExpression rx(QStringLiteral("^\\d{4}-\\d{2}-\\d{2}$"));
  QStringList days;
  for (const QString& d : QDir(folder).entryList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Name)) if (rx.match(d).hasMatch()) days << d;
  while (days.size() > keep) QDir(folder + "/" + days.takeFirst()).removeRecursively();
  return {};
}
}
