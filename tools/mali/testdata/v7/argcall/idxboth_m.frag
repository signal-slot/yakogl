precision mediump float;
uniform vec4 u[4];
uniform float k;
uniform int i;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(fpos.y * k + distance(max(u[int(abs(fpos.x))].xy, 0.0), fpos));
}
