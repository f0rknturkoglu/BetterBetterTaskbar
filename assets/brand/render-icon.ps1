# Renders the app icon (same geometry as bbtaskbar.svg) to PNG + multi-size ICO
# using WPF, which ships with Windows (no extra tools needed).
#   powershell -ExecutionPolicy Bypass -File assets\brand\render-icon.ps1
param([string]$OutDir = (Join-Path $PSScriptRoot '..'))
Add-Type -AssemblyName PresentationCore, PresentationFramework, WindowsBase

$xaml = @'
<Canvas xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Width="256" Height="256">
  <Rectangle Canvas.Left="16" Canvas.Top="16" Width="224" Height="224" RadiusX="44" RadiusY="44">
    <Rectangle.Fill>
      <LinearGradientBrush StartPoint="0,0" EndPoint="1,1">
        <GradientStop Offset="0" Color="#5AB0FF"/>
        <GradientStop Offset="0.55" Color="#2F6BF2"/>
        <GradientStop Offset="1" Color="#2A3BD6"/>
      </LinearGradientBrush>
    </Rectangle.Fill>
  </Rectangle>
  <Rectangle Canvas.Left="16" Canvas.Top="16" Width="224" Height="224" RadiusX="44" RadiusY="44">
    <Rectangle.Fill>
      <RadialGradientBrush Center="0.28,0.2" GradientOrigin="0.28,0.2" RadiusX="0.75" RadiusY="0.75">
        <GradientStop Offset="0" Color="#61FFFFFF"/>
        <GradientStop Offset="1" Color="#00FFFFFF"/>
      </RadialGradientBrush>
    </Rectangle.Fill>
  </Rectangle>
  <Rectangle Canvas.Left="17" Canvas.Top="17" Width="222" Height="222" RadiusX="43" RadiusY="43" Stroke="#38FFFFFF" StrokeThickness="2"/>

  <Rectangle Canvas.Left="58" Canvas.Top="52" Width="140" Height="94" RadiusX="16" RadiusY="16" Fill="#2EFFFFFF"/>
  <Path Data="M58,76 V68 A16,16 0 0 1 74,52 H182 A16,16 0 0 1 198,68 V76 Z" Fill="#4DFFFFFF"/>
  <Ellipse Canvas.Left="70" Canvas.Top="60" Width="8" Height="8" Fill="#BFFFFFFF"/>
  <Ellipse Canvas.Left="84" Canvas.Top="60" Width="8" Height="8" Fill="#80FFFFFF"/>

  <Rectangle Canvas.Left="42" Canvas.Top="168" Width="172" Height="50" RadiusX="25" RadiusY="25" Fill="#470B1A6B"/>
  <Rectangle Canvas.Left="40" Canvas.Top="162" Width="176" Height="50" RadiusX="25" RadiusY="25">
    <Rectangle.Fill>
      <LinearGradientBrush StartPoint="0,0" EndPoint="0,1">
        <GradientStop Offset="0" Color="#FFFFFF"/>
        <GradientStop Offset="1" Color="#E3EBFF"/>
      </LinearGradientBrush>
    </Rectangle.Fill>
  </Rectangle>
  <Rectangle Canvas.Left="56" Canvas.Top="172" Width="30" Height="30" RadiusX="9" RadiusY="9" Fill="#3B82F6"/>
  <Rectangle Canvas.Left="94" Canvas.Top="172" Width="30" Height="30" RadiusX="9" RadiusY="9" Fill="#10B981"/>
  <Rectangle Canvas.Left="132" Canvas.Top="172" Width="30" Height="30" RadiusX="9" RadiusY="9" Fill="#F59E0B"/>
  <Rectangle Canvas.Left="170" Canvas.Top="172" Width="30" Height="30" RadiusX="9" RadiusY="9" Fill="#EC4899"/>
  <Rectangle Canvas.Left="103" Canvas.Top="205" Width="12" Height="3.5" RadiusX="1.75" RadiusY="1.75" Fill="#2F6BF2"/>
</Canvas>
'@

function Render-Png([int]$size) {
    $canvas = [Windows.Markup.XamlReader]::Parse($xaml)
    $box = New-Object Windows.Controls.Viewbox
    $box.Width = $size; $box.Height = $size
    $box.Child = $canvas
    $box.Measure((New-Object Windows.Size $size, $size))
    $box.Arrange((New-Object Windows.Rect 0, 0, $size, $size))
    $box.UpdateLayout()
    $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap $size, $size, 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
    $bmp.Render($box)
    $enc = New-Object Windows.Media.Imaging.PngBitmapEncoder
    $enc.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
    $ms = New-Object IO.MemoryStream
    $enc.Save($ms)
    return ,$ms.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = @{}
foreach ($s in $sizes) { $pngs[$s] = Render-Png $s }
[IO.File]::WriteAllBytes((Join-Path $OutDir 'bbtaskbar.png'), (Render-Png 512))

# ICO container with PNG-compressed entries (supported since Windows Vista).
$ms = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter $ms
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($s in $sizes) {
    $b = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$b); $w.Write([byte]$b); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$s].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$s].Length
}
foreach ($s in $sizes) { $w.Write($pngs[$s]) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $OutDir 'bbtaskbar.ico'), $ms.ToArray())
Write-Output "wrote bbtaskbar.ico ($($ms.Length) bytes) and bbtaskbar.png to $OutDir"
