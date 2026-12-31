precision mediump float;
varying vec4 vh;
varying mediump vec4 vm;
uniform mat3 m;
uniform highp vec4 wh;
uniform sampler2D s;
void main() { vec3 t = texture2D(s, (m * vh.xyz).xy).xyz; gl_FragColor = vm; if (step(t, wh.xyz).x > 0.5) gl_FragColor = vm.yxzw; }
