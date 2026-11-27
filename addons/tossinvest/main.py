"""토스증권 애드온 진입점. 코드는 toss/ 아래에 있고(시험할 수 있게), 여기서는 SDK에 걸고 돌리기만 한다."""
from lucia_addon import Addon

from toss import wiring

addon = Addon()
wiring.register(addon)

if __name__ == "__main__":
    addon.run()
