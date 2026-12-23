// Tự tải lại trang khi file trong office/ thay đổi (server tăng số phiên bản sau mỗi lần dựng lại index).
// Đang nhập dở form thì KHÔNG tự tải lại (mất chữ), chỉ báo để bạn bấm tải lại khi xong.
(function () {
  var current = null;
  var dirty = false;
  var notified = false;

  function showStale() {
    if (notified) return;
    notified = true;
    var d = document.createElement('div');
    d.className = 'stale';
    d.setAttribute('role', 'status');
    d.innerHTML = '<span>Dữ liệu vừa thay đổi.</span><button type="button">Tải lại</button>';
    d.querySelector('button').onclick = function () { location.reload(); };
    document.body.appendChild(d);
  }

  // G17 trò chuyện: Enter gửi, Shift+Enter xuống dòng; cuộn xuống tin cuối
  document.addEventListener('keydown', function (e) {
    var t = e.target;
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && t.hasAttribute && t.hasAttribute('data-enter-submit') && t.value.trim()) {
      e.preventDefault();
      if (t.form.requestSubmit) t.form.requestSubmit(); else t.form.submit();
    }
  });
  var cms = document.getElementById('cms');
  if (cms) { var lastCm = cms.lastElementChild; if (lastCm) lastCm.scrollIntoView({ block: 'end' }); }

  // Màn Live run: hỏi sự kiện mới mỗi giây, không tự tải lại theo phiên bản (agent đổi file liên tục)
  var live = document.querySelector('[data-live]');
  if (live) {
    var next = +live.dataset.next || 0;
    var row = function (kind, e) {
      var li = document.createElement('li'); li.className = 'lv-' + kind;
      var t = document.createElement('span'); t.className = 'lv-t'; t.textContent = e.t + 's';
      var x = document.createElement('span'); x.className = 'lv-x'; x.textContent = e.text;
      li.appendChild(t); li.appendChild(x); live.appendChild(li);
      return x;
    };
    // G17 Đợt 2: `delta` = mẩu chữ đang viết, nối vào 1 dòng; `text` (đoạn đủ) đến sau thì thay dòng đó, không lặp chữ
    var draft = null;
    var pollLive = function () {
      fetch('/api/runs/' + live.dataset.live + '?after=' + next, { cache: 'no-store' })
        .then(function (r) { return r.json(); })
        .then(function (d) {
          var atBottom = live.scrollTop + live.clientHeight >= live.scrollHeight - 20;
          var empty = live.querySelector('.empty'); if (empty && d.events.length) empty.remove();
          d.events.forEach(function (e) {
            if (e.kind === 'delta') {
              if (draft) draft.textContent += e.text; else { draft = row('text', e); draft.parentNode.classList.add('lv-draft'); }
            } else if (e.kind === 'text' && draft) {
              draft.textContent = e.text; draft.parentNode.classList.remove('lv-draft'); draft = null;
            } else {
              row(e.kind, e);
            }
          });
          next = d.next;
          if (atBottom) live.scrollTop = live.scrollHeight;
          if (d.done) { setTimeout(function () { location.reload(); }, 800); return; }
          setTimeout(pollLive, 1000);
        })
        .catch(function () { setTimeout(pollLive, 3000); });
    };
    live.scrollTop = live.scrollHeight;
    pollLive();
    return wire();
  }

  // Màn Văn phòng (G10): hỏi phần thân mỗi 2 giây rồi thay vào, không tải lại cả trang (thời gian phải chạy).
  // Đang dùng bàn phím trong vùng này thì để lượt sau, không làm mất chỗ đang chọn.
  var office = document.querySelector('[data-office]');
  if (office) {
    var say = document.getElementById('office-say');
    var lastHtml = office.innerHTML;
    var pollOffice = function () {
      fetch('/office/live', { cache: 'no-store' })
        .then(function (r) { if (!r.ok) throw r.status; return r.text(); })
        .then(function (html) {
          if (html !== lastHtml && !office.contains(document.activeElement)) {
            lastHtml = html;
            office.innerHTML = html;
            var top = office.querySelector('[data-say]');
            if (say && top && say.textContent !== top.dataset.say) say.textContent = top.dataset.say;
          }
          setTimeout(pollOffice, 2000);
        })
        .catch(function () { setTimeout(pollOffice, 5000); });
    };
    setTimeout(pollOffice, 2000);
    return wire();
  }

  function tick() {
    fetch('/api/version', { cache: 'no-store' })
      .then(function (r) { return r.text(); })
      .then(function (v) {
        if (current !== null && v !== current) {
          if (dirty) { showStale(); current = v; setTimeout(tick, 2000); return; }
          sessionStorage.setItem('vo-scroll', String(window.scrollY));
          location.reload();
          return;
        }
        current = v;
        setTimeout(tick, 2000);
      })
      .catch(function () { setTimeout(tick, 5000); });
  }
  tick();

  var y = sessionStorage.getItem('vo-scroll');
  if (y) { sessionStorage.removeItem('vo-scroll'); window.scrollTo(0, +y); }

  wire();
  function wire() {
  // Bộ lọc: đổi lựa chọn là lọc ngay
  document.querySelectorAll('select[data-autosubmit]').forEach(function (el) {
    el.addEventListener('change', function () { el.form.submit(); });
  });

  // Form ghi (method=post): đánh dấu đang nhập dở, hỏi lại trước thao tác khó hoàn tác
  document.querySelectorAll('form[method=post]').forEach(function (f) {
    f.addEventListener('input', function () { dirty = true; });
    f.addEventListener('submit', function (e) {
      var b = e.submitter;
      if (b && b.hasAttribute('data-need-note')) {
        var n = f.querySelector('[name=note]');
        if (n && !n.value.trim()) {
          e.preventDefault();
          n.setCustomValidity('Cần ghi lý do để PM biết phải sửa gì.');
          n.reportValidity();
          n.addEventListener('input', function () { n.setCustomValidity(''); }, { once: true });
          return;
        }
      }
      if (b && b.dataset.confirm && !confirm(b.dataset.confirm)) { e.preventDefault(); return; }
      dirty = false;
      f.querySelectorAll('button').forEach(function (x) { setTimeout(function () { x.disabled = true; }, 0); });
    });
  });
  }
})();
