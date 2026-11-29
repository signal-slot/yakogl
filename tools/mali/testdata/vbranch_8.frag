#version 100
/* Not lowered: a compare of two lanes of one varying (Mesa folds the narrowed compare back to FCMP_OR.f32). */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec2 c = v_uv;
    if (v_uv.x > v_uv.y) {
        c = c * 0.5;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
