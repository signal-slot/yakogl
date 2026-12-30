varying highp float v_a[1];
varying highp vec3 v_b;
void main() {
    gl_FragColor = vec4(v_b * v_a[0], v_a[0]);
}
