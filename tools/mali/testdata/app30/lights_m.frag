precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform int u_count;
uniform vec3 u_light_pos[8];
uniform vec3 u_light_color[8];
uniform vec3 u_eye;
uniform sampler2D u_albedo;
void main() {
    vec3 n = normalize(v_normal);
    vec3 to_eye = normalize(u_eye - v_pos);
    vec3 sum = vec3(0.04);
    for (int i = 0; i < 8; i++) {
        if (i >= u_count)
            break;
        vec3 d = u_light_pos[i] - v_pos;
        float dist2 = dot(d, d);
        vec3 l = d * inversesqrt(dist2);
        float diffuse = max(dot(n, l), 0.0);
        float shine = pow(max(dot(n, normalize(l + to_eye)), 0.0), 32.0);
        sum += u_light_color[i] * (diffuse + 0.3 * shine) / (1.0 + dist2);
    }
    gl_FragColor = vec4(sum * texture2D(u_albedo, v_uv).rgb, 1.0);
}
