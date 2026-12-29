precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_image;
uniform mat4 u_matrix;
uniform vec4 u_offset;
void main() {
    vec4 c = texture2D(u_image, v_uv);
    if (c.a > 0.0)
        c.rgb /= c.a;
    c = clamp(u_matrix * c + u_offset, 0.0, 1.0);
    gl_FragColor = vec4(c.rgb * c.a, c.a);
}
