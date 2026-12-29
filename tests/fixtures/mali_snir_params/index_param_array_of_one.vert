struct Light { vec3 position; vec3 diffuse; vec3 specular; vec3 attenuation; };
uniform Light u_lights[1];
attribute vec4 a_position;
attribute vec3 a_normal;
varying vec3 v_color;
vec3 f(int ndx, vec3 normal) { return dot(u_lights[ndx].position, normal) * u_lights[ndx].diffuse; }
void main()
{
    vec3 color = vec3(0.0);
    for (int i = 0; i < 1; i++)
        color += f(i, a_normal);
    v_color = color;
    gl_Position = a_position;
}
