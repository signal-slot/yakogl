attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec3 v_color;

void main()
{
    gl_Position = a_position;
    mediump vec3 coords = vec3(a_coords);
    mediump vec3 tmp;
    for (int i = 0; i < 3; i++)
    {
        tmp[i] = coords.x;
        coords = coords.yzx * 0.5;
    }
    mediump float res = 0.0;
    for (int i = 0; i < 3; i++)
        res += tmp[i];
    v_color = vec3(res);
}
