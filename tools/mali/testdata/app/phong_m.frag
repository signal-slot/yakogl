precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
struct Material { vec3 ambient; vec3 diffuse; vec3 specular; float shininess; };
struct PointLight { vec3 position; vec3 color; vec3 attenuation; };
uniform Material u_material;
uniform PointLight u_lights[4];
uniform int u_count;
uniform vec3 u_eye;
vec3 shade(PointLight l, Material m, vec3 n, vec3 v) {
    vec3 d = l.position - v_world;
    float r = length(d);
    d /= r;
    float att = 1.0 / dot(l.attenuation, vec3(1.0, r, r * r));
    float nl = max(dot(n, d), 0.0);
    float s = nl > 0.0 ? pow(max(dot(reflect(-d, n), v), 0.0), m.shininess) : 0.0;
    return l.color * att * (m.diffuse * nl + m.specular * s);
}
void main() {
    vec3 n = normalize(v_normal);
    vec3 v = normalize(u_eye - v_world);
    vec3 c = u_material.ambient;
    for (int i = 0; i < 4; i++) {
        if (i >= u_count) break;
        c += shade(u_lights[i], u_material, n, v);
    }
    gl_FragColor = vec4(c, 1.0);
}
