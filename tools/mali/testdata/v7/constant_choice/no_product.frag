precision highp float;
varying highp vec4 v;

void main() {
    vec3 t = abs(v.xyz);
    gl_FragColor = vec4((0.5 > 0.25 ? t : v.xyz) * 2.0, 1.0);
}
