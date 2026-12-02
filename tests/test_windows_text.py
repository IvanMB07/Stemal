from stemal.windows_text import _event,INPUT_KEYBOARD,KEYEVENTF_UNICODE,KEYEVENTF_KEYUP

def test_unicode_keyboard_event_layout():
    item=_event(scan=0x00F1,flags=KEYEVENTF_UNICODE)
    assert item.type==INPUT_KEYBOARD and item.union.ki.wScan==0x00F1 and item.union.ki.dwFlags==KEYEVENTF_UNICODE

def test_key_up_flag(): assert _event(vk=0x41,flags=KEYEVENTF_KEYUP).union.ki.dwFlags==KEYEVENTF_KEYUP

def test_utf16_surrogate_pair_round_trip():
    value="A😀ñ"; raw=value.encode("utf-16-le"); units=[int.from_bytes(raw[i:i+2],"little") for i in range(0,len(raw),2)]
    assert b"".join(x.to_bytes(2,"little") for x in units).decode("utf-16-le")==value
