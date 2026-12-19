attribute vec4 a_pos;
attribute vec4 a_attr;
varying vec4 v_c;

void main() {
  gl_Position = a_pos;
  if (a_attr.x > 0.5) v_c = vec4(1.0, 0.0, 0.0, 1.0);
  else v_c = vec4(0.0, 1.0, 0.0, 1.0);
}
