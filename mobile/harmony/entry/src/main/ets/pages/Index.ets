import { ShuffleQueue } from './ShuffleQueue';
import native from 'libreimu_native.so';
import { common } from '@kit.AbilityKit';
import { fileIo as fs, picker } from '@kit.CoreFileKit';
import { media } from '@kit.MediaKit';
import { BusinessError } from '@kit.BasicServicesKit';
interface Track { id: string; title: string; path: string; }
interface ShuffleData { indices: number[]; }
interface ShuffleReply { ok: boolean; data: ShuffleData; }
class TrackSource implements IDataSource {
  private values: Track[] = [];
  private listeners: DataChangeListener[] = [];
  totalCount(): number { return this.values.length; }
  getData(index: number): Track { return this.values[index]; }
  registerDataChangeListener(listener: DataChangeListener): void { if (!this.listeners.includes(listener)) this.listeners.push(listener); }
  unregisterDataChangeListener(listener: DataChangeListener): void { const i = this.listeners.indexOf(listener); if (i >= 0) this.listeners.splice(i, 1); }
  replace(values: Track[]): void { this.values = values; this.listeners.forEach((listener: DataChangeListener) => { listener.onDataReloaded(); }); }
}
@Entry
@Component
struct Index {
  @State tracks: Track[] = [];
  @State current: number = -1;
  @State playing: boolean = false;
  @State status: string = '添加自己的音乐，开始聆听。';
  @State settings: boolean = false;
  @State positionMs: number = 0;
  @State duration: number = 0;
  @State importing: boolean = false;
  @State random: boolean = false;
  private dataSource: TrackSource = new TrackSource();
  private player?: media.AVPlayer;
  private source?: fs.File;
  private generation: number = 0;
  @State canGoBack: boolean = false;
  private queue: ShuffleQueue = new ShuffleQueue();
  private context(): common.UIAbilityContext { return this.getUIContext().getHostContext() as common.UIAbilityContext; }
  aboutToAppear(): void { try { this.tracks = JSON.parse(fs.readTextSync(`${this.context().filesDir}/library.json`)) as Track[]; this.dataSource.replace(this.tracks); } catch (_) {} }
  aboutToDisappear(): void { this.generation++; this.dispose(); }
  private async dispose(): Promise<void> {
    const p = this.player, source = this.source; this.player = undefined; this.source = undefined; this.playing = false;
    if (p) { try { await p.release(); } catch (_) {} }
    if (source) { try { fs.closeSync(source); } catch (_) {} }
  }
  private async importMusic(): Promise<void> {
    if (this.importing) return; this.importing = true;
    try {
      const uris = await new picker.DocumentViewPicker(this.context()).select({ maxSelectNumber: 50, fileSuffixFilters: ['音频|.mp3,.flac,.wav,.ogg,.m4a'] });
      const added: Track[] = [];
      for (let i = 0; i < uris.length; i++) {
        const title = decodeURIComponent(uris[i].substring(uris[i].lastIndexOf('/') + 1)).split('?')[0];
        const suffix = title.substring(title.lastIndexOf('.')).toLowerCase();
        if (!['.mp3', '.flac', '.wav', '.ogg', '.m4a'].includes(suffix)) continue;
        const id = `${Date.now()}-${i}`, path = `${this.context().filesDir}/${id}${suffix}`;
        const source = await fs.open(uris[i], fs.OpenMode.READ_ONLY);
        try { await fs.copyFile(source.fd, path); } finally { await fs.close(source); }
        added.push({ id: id, title: title, path: path });
      }
      const next = this.tracks.concat(added), path = `${this.context().filesDir}/library.json`;
      const file = fs.openSync(`${path}.pending`, fs.OpenMode.CREATE | fs.OpenMode.WRITE_ONLY | fs.OpenMode.TRUNC);
      try { fs.writeSync(file.fd, JSON.stringify(next)); } finally { fs.closeSync(file); }
      fs.renameSync(`${path}.pending`, path); this.tracks = next; this.dataSource.replace(next);
      this.status = `已添加 ${added.length} 首。音频副本保存在应用内，占用设备存储。`;
    } catch (error) { this.status = `导入失败：${(error as BusinessError).message}`; }
    finally { this.importing = false; }
  }
  private async load(index: number): Promise<void> {
    if (index < 0 || index >= this.tracks.length) return;
    this.canGoBack = this.queue.canGoBack();
    const token = ++this.generation; await this.dispose(); if (token !== this.generation) return;
    try {
      const p = await media.createAVPlayer(); if (token !== this.generation) { await p.release(); return; }
      this.player = p; this.current = index; this.positionMs = 0; this.duration = 0;
      p.on('stateChange', (state: string) => {
        if (token !== this.generation) return;
        if (state === 'initialized') p.prepare().catch((e: BusinessError) => { this.status = e.message; });
        if (state === 'prepared') { this.duration = p.duration; p.play().catch((e: BusinessError) => { this.status = e.message; }); }
        this.playing = state === 'playing';
        if (state === 'playing') this.status = '正在播放 · 本地音频';
        if (state === 'completed') this.next();
      });
      p.on('timeUpdate', (time: number) => { if (token === this.generation) this.positionMs = time; });
      p.on('error', (e: BusinessError) => { if (token === this.generation) { this.playing = false; this.status = `播放失败：${e.message}`; } });
      const file = await fs.open(this.tracks[index].path, fs.OpenMode.READ_ONLY);
      if (token !== this.generation) { await fs.close(file); return; }
      this.source = file; p.fdSrc = { fd: file.fd, offset: 0, length: fs.statSync(file.fd).size };
    } catch (error) { if (token === this.generation) this.status = `无法播放：${(error as BusinessError).message}`; }
  }
  private async toggle(): Promise<void> {
    try { if (!this.player) { if (this.random) this.next(); else await this.load(0); return; } if (this.playing) await this.player.pause(); else await this.player.play(); }
    catch (error) { this.status = (error as BusinessError).message; }
  }
  private setRandom(enabled: boolean): void {
    this.random = enabled;
    this.queue.reset(this.current);
    this.canGoBack = false;
  }
  private refill(current: number): number[] {
    if (this.tracks.length === 1) return [0];
    const result = JSON.parse(native.request(JSON.stringify({ operation: 'shuffle_preview', count: this.tracks.length, current: current >= 0 ? current : null }))) as ShuffleReply;
    if (!result.ok) { this.status = '无法生成随机播放列表。'; return []; }
    return result.data.indices;
  }
  private previous(): void {
    this.load(this.random ? this.queue.previous() : Math.max(0, this.current - 1));
  }
  private next(): void {
    this.load(this.random ? this.queue.next((current: number) => this.refill(current)) : this.current + 1);
  }
  private seek(value: number): void { if (this.player && (this.player.state === 'playing' || this.player.state === 'paused')) this.player.seek(value); }
  private time(value: number): string { return `${Math.floor(value / 60000)}:${Math.floor(value / 1000 % 60).toString().padStart(2, '0')}`; }
  build() {
    Column({ space: 0 }) {
      Column({ space: 10 }) {
        Text('REIMU / MUSIC').fontColor('#65dfc1').fontSize(12).letterSpacing(3)
        Text(this.settings ? '设置' : '音乐库').fontColor('#f5f5f2').fontSize(48).fontWeight(FontWeight.Lighter)
        Row({ space: 24 }) {
          Text('本地音乐').fontColor(this.settings ? '#8a9290' : '#65dfc1').onClick(() => { this.settings = false; })
          Text('设置').fontColor(this.settings ? '#65dfc1' : '#8a9290').onClick(() => { this.settings = true; })
        }.padding({ top: 12, bottom: 12 })
      }.alignItems(HorizontalAlign.Start).width('100%').padding({ left: 22, right: 22, top: 28, bottom: 8 })
      if (this.settings) {
        Column({ space: 18 }) {
          Text('HarmonyOS NEXT · 本地播放开发版').fontColor('#f5f5f2')
          Text('使用系统选择器导入自己的音频；应用内副本会占用存储，删除应用会删除副本。').fontColor('#8a9290')
          Text('网易云、歌词界面、后台播放与系统媒体会话尚未接入。').fontColor('#8a9290')
          Button('检查 Rust 核心').onClick(() => { this.status = native.request('{"operation":"capabilities"}'); })
        }.padding(22).alignItems(HorizontalAlign.Start).layoutWeight(1)
      } else {
        Row({ space: 8 }) {
          Button('添加音乐').enabled(!this.importing).onClick(() => { this.importMusic(); })
          Button('播放全部').enabled(this.tracks.length > 0).onClick(() => { this.setRandom(false); this.load(0); })
          Button('随机').enabled(this.tracks.length > 0).onClick(() => { this.setRandom(true); this.next(); })
        }.padding({ left: 22, right: 22, bottom: 12 }).width('100%')
        List() {
          if (this.tracks.length === 0) { ListItem() { Text('把自己的音乐带进来。').fontColor('#8a9290').padding(22) } }
          LazyForEach(this.dataSource, (track: Track, index: number) => {
            ListItem() { Row({ space: 12 }) { Text('♪').fontSize(24).fontColor('#65dfc1'); Text(track.title).fontSize(16).maxLines(2).layoutWeight(1).fontColor(this.current === index ? '#65dfc1' : '#f5f5f2') }.padding({ top: 16, bottom: 16 }).width('100%') }.onClick(() => { this.load(this.random ? this.queue.select(index) : index); })
          }, (track: Track) => track.id)
        }.layoutWeight(1).padding({ left: 22, right: 22 })
      }
      Text(this.status).fontColor('#8a9290').fontSize(11).maxLines(3).padding({ left: 22, right: 22, top: 8, bottom: 8 }).width('100%')
      Column({ space: 8 }) {
        Text(this.current >= 0 ? this.tracks[this.current].title : '准备好聆听。').fontColor('#f5f5f2').maxLines(1).width('100%')
        Slider({ value: this.positionMs, min: 0, max: Math.max(1, this.duration), step: 100 }).onChange((value: number, mode: SliderChangeMode) => { if (mode === SliderChangeMode.End || mode === SliderChangeMode.Click) this.seek(value); })
        Row() { Text(this.time(this.positionMs)).fontColor('#8a9290'); Blank(); Text(this.time(this.duration)).fontColor('#8a9290') }.width('100%')
        Row({ space: 12 }) {
          Button(this.random ? '随机' : '顺序').onClick(() => { this.setRandom(!this.random); })
          Button('上一首').enabled(this.random ? this.canGoBack : this.current >= 0).onClick(() => { this.previous(); })
          Button(this.playing ? '暂停' : '播放').enabled(this.tracks.length > 0).onClick(() => { this.toggle(); })
          Button('下一首').enabled(this.tracks.length > 0).onClick(() => { this.next(); })
        }
      }.padding({ left: 18, right: 18, top: 12, bottom: 24 }).backgroundColor('#17201b').width('100%')
    }.width('100%').height('100%').backgroundColor('#0e1011')
  }
}
