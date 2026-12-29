precision mediump float;
uniform vec4 u[4];
uniform float k;
uniform int i;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(fpos.y * k + distance(u[int(floor(fpos.x))].xy, fpos));
}
