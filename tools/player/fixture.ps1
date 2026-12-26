param([string]$Ffmpeg = 'ffmpeg', [int]$Seconds = 90)
# 25 fps, each frame has a binary index between two colour sentinels.
$boxes = @('drawbox=x=0:y=430:w=1920:h=220:color=black:t=fill',
           'drawbox=x=0:y=430:w=120:h=220:color=red:t=fill',
           'drawbox=x=1800:y=430:w=120:h=220:color=blue:t=fill')
foreach ($i in 0..13) {
    $x = ($i + 1) * 120
    $divisor = 1 -shl $i
    $boxes += "drawbox=x=${x}:y=430:w=120:h=220:color=white:t=fill:enable='mod(floor(n/$divisor),2)'"
}
& $Ffmpeg -nostdin -n -loglevel error -f lavfi -i testsrc2=size=1920x1080:rate=25 -f lavfi -i anullsrc=r=48000:cl=stereo -t $Seconds -vf ($boxes -join ',') -c:v libx264 -preset veryfast -threads 4 -b:v 4M -g 50 -sc_threshold 0 -c:a aac -movflags +faststart sample.mp4
if ($LASTEXITCODE) { throw 'MP4 generation failed' }
& $Ffmpeg -nostdin -n -loglevel error -i sample.mp4 -c copy -hls_time 2 -hls_list_size 0 sample.m3u8
if ($LASTEXITCODE) { throw 'HLS generation failed' }
