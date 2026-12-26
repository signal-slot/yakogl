/* elements of a sampler array passed as parameters beside a value: a shape written for this set */
attribute vec4 pos;
varying vec2 v_uv;
void main() { gl_Position = pos; v_uv = pos.xy; }
