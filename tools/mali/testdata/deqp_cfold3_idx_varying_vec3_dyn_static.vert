attribute highp vec4 a_position;
attribute highp vec4 a_coords;
uniform mediump int ui_four;
varying mediump vec3 var[4];

void main()
{
    gl_Position = a_position;
    mediump vec3 coords = vec3(a_coords);
    for (int i = 0; i < ui_four; i++)
    {
        var[i] = vec3(coords);
        coords = coords * 0.5;
    }
}
