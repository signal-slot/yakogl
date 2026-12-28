precision mediump float;
varying vec3 v_pos;
varying vec3 v_tangent;
varying vec2 v_uv;
uniform sampler2D u_strands;
uniform vec3 u_sun;
uniform vec3 u_eye;
float glint(vec3 t, vec3 h, float power) {
    float d = dot(t, h);
    return smoothstep(-1.0, 0.0, d) * pow(sqrt(1.0 - d * d), power);
}
void main() {
    vec4 s = texture2D(u_strands, v_uv);
    vec3 t = normalize(v_tangent);
    vec3 h = normalize(u_sun + normalize(u_eye - v_pos));
    float d = dot(t, u_sun);
    vec3 c = s.rgb * sqrt(max(1.0 - d * d, 0.0));
    c += vec3(0.3) * glint(t, h, 80.0) + s.rgb * glint(t, h, 12.0) * 0.5;
    gl_FragColor = vec4(c, s.a);
}
