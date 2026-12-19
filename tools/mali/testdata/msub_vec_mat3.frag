varying mediump vec4 v_coords;
uniform mediump int ui_three;

void main()
{
    mediump vec4 coords = v_coords;
    mediump mat3 tmp;
    tmp[0] = vec3(coords);
    tmp[1] = vec3(coords.yzwx) * 0.5;
    tmp[2] = vec3(coords.zwxy) * 0.25;
    mediump vec3 res = vec3(0.0);
    for (int i = 0; i < ui_three; i++)
        res += tmp[i];
    gl_FragColor = vec4(res, 1.0);
}
