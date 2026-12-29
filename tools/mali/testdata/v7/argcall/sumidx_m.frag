precision mediump float;
uniform vec4 u[4];
uniform float k;
uniform int i;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(max(fpos.x, fpos.y) + length(max(u[i].xy - fpos, 0.0)));
}
