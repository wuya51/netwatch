"""Add a dedicated netwatch profile to Windows Terminal settings.json."""
import json

CFG = r'C:\Users\Administrator\AppData\Local\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json'
GUID = '{9f3c7a41-5d28-4e19-8b62-3c0e7a9d4f11}'

with open(CFG, encoding='utf-8-sig') as f:
    data = json.load(f)

profiles = data.setdefault('profiles', {})
lst = profiles.setdefault('list', [])

# Remove any previous netwatch profile by GUID to stay idempotent
lst[:] = [p for p in lst if p.get('guid', '').lower() != GUID.lower()]

profile = {
    'commandline': r'E:\netwatch\dist\netwatch.exe',
    'guid': GUID,
    'icon': r'E:\netwatch\dist\netwatch.ico',
    'name': 'Netwatch 网络监控',
    'startingDirectory': r'E:\netwatch\dist',
    'tabTitle': 'Netwatch 网络监控',
    'title': 'Netwatch 网络监控',
    'closeOnExit': 'always',
    'suppressApplicationTitle': True,
    'padding': '8',
    'fontSize': 11,
    'colorScheme': 'Campbell',
}
lst.append(profile)

with open(CFG, 'w', encoding='utf-8') as f:
    json.dump(data, f, ensure_ascii=False, indent=4)

print('profile added:', profile['name'])
print('guid:', GUID)
print('total profiles:', len(lst))
