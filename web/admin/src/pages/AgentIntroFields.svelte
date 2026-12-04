<script lang="ts">
  import { TextArea, TextField } from '../ui';

  // 소개서 칸 다섯(만들기와 세부 화면이 함께 쓴다). 칸마다 600자까지다. Lucia가 일을 맡길 때 읽는 글이다.
  let {
    one_line = '',
    specialty = '',
    strengths = '',
    weaknesses = '',
    brief_hints = '',
  }: { one_line?: string; specialty?: string; strengths?: string; weaknesses?: string; brief_hints?: string } = $props();
</script>

<TextField label="한 줄 소개" name="one_line" maxlength={600} value={one_line} placeholder="예: 레포를 읽고 고치는 개발 담당" />
<TextArea label="전문 분야" name="specialty" rows={3} maxlength={600} value={specialty} placeholder="예: Rust·TypeScript 코드 수정, 시험 작성, 코드 리뷰" />
<TextArea label="잘하는 것" name="strengths" rows={3} maxlength={600} value={strengths} placeholder="예: 큰 레포에서 원인 찾기, 시험을 돌려 가며 고치기" />
<TextArea
  label="못하는 것·맡기지 말 것"
  name="weaknesses"
  rows={3}
  maxlength={600}
  value={weaknesses}
  placeholder="예: 한국어 글 다듬기, 일정·메일(자료를 주지 않음), 웹 조사"
/>
<TextArea
  label="맡길 때 알려 줄 것"
  name="brief_hints"
  rows={3}
  maxlength={600}
  value={brief_hints}
  placeholder="예: 레포 주소, 재현 방법, 끝났다고 볼 기준"
/>
