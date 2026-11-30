package main

import (
	"bytes"
	"fmt"
	"image"
	"image/jpeg"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"

	"golang.org/x/image/draw"
)

type Image struct {
	W, H int
	Pix  []byte
}

func decodePPM(path string) (*Image, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	return decodePPMReader(f)
}

func decodePPMReader(r io.Reader) (*Image, error) {
	data, err := io.ReadAll(r)
	if err != nil {
		return nil, err
	}
	if len(data) < 2 || data[0] != 'P' || data[1] != '6' {
		return nil, fmt.Errorf("unsupported image format")
	}
	fields := []int{}
	i := 2
	for len(fields) < 3 && i < len(data) {
		for i < len(data) && (data[i] == ' ' || data[i] == '\n' || data[i] == '\r' || data[i] == '\t') {
			i++
		}
		if i < len(data) && data[i] == '#' {
			for i < len(data) && data[i] != '\n' {
				i++
			}
			continue
		}
		start := i
		for i < len(data) && data[i] >= '0' && data[i] <= '9' {
			i++
		}
		if start == i {
			break
		}
		n, _ := strconv.Atoi(string(data[start:i]))
		fields = append(fields, n)
	}
	if len(fields) < 3 {
		return nil, fmt.Errorf("bad PPM header")
	}
	i++
	w, h := fields[0], fields[1]
	if len(data)-i < w*h*3 {
		return nil, fmt.Errorf("truncated PPM")
	}
	pix := make([]byte, w*h*3)
	copy(pix, data[i:i+w*h*3])
	return &Image{W: w, H: h, Pix: pix}, nil
}

func (im *Image) rgba() *image.RGBA {
	rgba := image.NewRGBA(image.Rect(0, 0, im.W, im.H))
	for y := 0; y < im.H; y++ {
		for x := 0; x < im.W; x++ {
			s := (y*im.W + x) * 3
			d := y*rgba.Stride + x*4
			rgba.Pix[d+0] = im.Pix[s+0]
			rgba.Pix[d+1] = im.Pix[s+1]
			rgba.Pix[d+2] = im.Pix[s+2]
			rgba.Pix[d+3] = 0xff
		}
	}
	return rgba
}

func scaledDims(w, h, maxWidth int) (int, int) {
	if maxWidth <= 0 || w <= maxWidth {
		return w, h
	}
	nw := maxWidth
	nh := h * nw / w
	if nh < 1 {
		nh = 1
	}
	return nw, nh
}

func (im *Image) resizeMax(maxWidth int) *Image {
	nw, nh := scaledDims(im.W, im.H, maxWidth)
	if nw == im.W && nh == im.H {
		return im
	}
	src := im.rgba()
	dst := image.NewRGBA(image.Rect(0, 0, nw, nh))
	draw.BiLinear.Scale(dst, dst.Bounds(), src, src.Bounds(), draw.Over, nil)
	out := &Image{W: nw, H: nh, Pix: make([]byte, nw*nh*3)}
	for y := 0; y < nh; y++ {
		for x := 0; x < nw; x++ {
			s := y*dst.Stride + x*4
			d := (y*nw + x) * 3
			out.Pix[d+0] = dst.Pix[s+0]
			out.Pix[d+1] = dst.Pix[s+1]
			out.Pix[d+2] = dst.Pix[s+2]
		}
	}
	return out
}

func encodeJPEG(im *Image, quality int) ([]byte, error) {
	if quality <= 0 || quality > 100 {
		quality = 80
	}
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, im.rgba(), &jpeg.Options{Quality: quality}); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func writePPM(path string, im *Image) error {
	f, err := os.Create(path)
	if err != nil {
		return err
	}
	defer f.Close()
	if _, err := fmt.Fprintf(f, "P6\n%d %d\n255\n", im.W, im.H); err != nil {
		return err
	}
	_, err = f.Write(im.Pix)
	return err
}

func encodeWebP(im *Image, quality int) ([]byte, error) {
	bin, err := exec.LookPath("cwebp")
	if err != nil {
		return nil, err
	}
	dir, err := os.MkdirTemp("", "mcp-mango-webp-")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(dir)
	in := filepath.Join(dir, "in.ppm")
	out := filepath.Join(dir, "out.webp")
	if err := writePPM(in, im); err != nil {
		return nil, err
	}
	cmd := exec.Command(bin, "-quiet", "-q", strconv.Itoa(quality), in, "-o", out)
	if err := cmd.Run(); err != nil {
		return nil, err
	}
	return os.ReadFile(out)
}

func encodeImage(im *Image, format string, quality int) ([]byte, string, error) {
	switch strings.ToLower(format) {
	case "webp":
		data, err := encodeWebP(im, quality)
		if err == nil {
			return data, "image/webp", nil
		}
		fallthrough
	case "jpeg", "jpg", "":
		data, err := encodeJPEG(im, quality)
		return data, "image/jpeg", err
	default:
		data, err := encodeJPEG(im, quality)
		return data, "image/jpeg", err
	}
}
