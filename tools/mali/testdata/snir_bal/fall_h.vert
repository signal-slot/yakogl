attribute vec3 o;
attribute vec3 d;
attribute vec2 l;
uniform vec3 g;
uniform float u;
varying vec4 v;
void main() {
    float t = u - l.x;
    v = vec4(t);
    gl_Position = vec4(o + d * t + 0.5 * g * t * t, 1.0);
}
