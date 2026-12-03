from PIL import Image

sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
image = Image.open("assets/icon.png").convert("RGBA")
image.save("assets/icon.ico", sizes=sizes)
