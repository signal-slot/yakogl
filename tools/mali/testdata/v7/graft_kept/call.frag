precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform int n;
void main() {
    vec3 r = abs(u[n].xyz) + refract(v.xyz, h.xyz, 0.5);
    gl_FragColor = vec4(r, 1.0);
}
