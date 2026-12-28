varying mediump vec4 v_coords;

void main()
{
    mediump float coords = float(v_coords);
    mediump float arr[4];
    for (int i = 0; i < 4; i++)
    {
        arr[i] = float(coords);
        coords = coords * 0.5;
    }
    mediump float res = float(0.0);
    for (int i = 0; i < 4; i++)
        res += arr[i];
    gl_FragColor = vec4(res, 0.0, 0.0, 1.0);
}
