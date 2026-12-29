precision mediump float;
uniform vec4 u[4];
uniform float k;
uniform int i;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(length(u[int(max(fpos.x, 0.0))].xy));
}
